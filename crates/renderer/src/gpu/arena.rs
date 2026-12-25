use std::ops::Range;

const PAGE_BYTES: u64 = 64 << 20;

#[derive(Clone, Debug)]
pub(super) struct Spot {
    pub(super) page: usize,
    pub(super) quads: Range<u32>,
}

struct Page {
    buffer: wgpu::Buffer,
    room: u32,
    free: Vec<Range<u32>>,
}

pub(super) struct Arena {
    label: &'static str,
    quad_bytes: u64,
    usage: wgpu::BufferUsages,
    pages: Vec<Option<Page>>,
}

fn take(free: &mut Vec<Range<u32>>, count: u32) -> Option<Range<u32>> {
    let index = free.iter().position(|gap| gap.end - gap.start >= count)?;
    let start = free[index].start;
    free[index].start += count;
    if free[index].is_empty() {
        free.remove(index);
    }
    Some(start..start + count)
}

fn give(free: &mut Vec<Range<u32>>, range: Range<u32>) {
    let index = free.partition_point(|gap| gap.start < range.start);
    free.insert(index, range);
    for left in [index, index.wrapping_sub(1)] {
        if left < free.len()
            && free
                .get(left + 1)
                .is_some_and(|gap| gap.start == free[left].end)
        {
            free[left].end = free[left + 1].end;
            free.remove(left + 1);
        }
    }
}

impl Arena {
    pub(super) fn new(label: &'static str, vertex_bytes: usize, usage: wgpu::BufferUsages) -> Self {
        Self {
            label,
            quad_bytes: vertex_bytes as u64 * 4,
            usage: usage | wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            pages: Vec::new(),
        }
    }

    pub(super) fn store(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        data: &[u8],
    ) -> Option<Spot> {
        let count = (data.len() as u64 / self.quad_bytes) as u32;
        if count == 0 {
            return None;
        }
        let found = self.pages.iter_mut().enumerate().find_map(|(index, page)| {
            let quads = take(&mut page.as_mut()?.free, count)?;
            Some(Spot { page: index, quads })
        });
        let spot = found.unwrap_or_else(|| {
            let room = count.max((PAGE_BYTES / self.quad_bytes) as u32);
            let page = Page {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(self.label),
                    size: u64::from(room) * self.quad_bytes,
                    usage: self.usage,
                    mapped_at_creation: false,
                }),
                room,
                free: if count < room {
                    vec![count..room]
                } else {
                    Vec::new()
                },
            };
            let index = self.pages.iter().position(Option::is_none);
            let index = index.unwrap_or(self.pages.len());
            self.pages
                .resize_with(self.pages.len().max(index + 1), || None);
            self.pages[index] = Some(page);
            Spot {
                page: index,
                quads: 0..count,
            }
        });
        let offset = u64::from(spot.quads.start) * self.quad_bytes;
        queue.write_buffer(self.buffer(spot.page), offset, data);
        Some(spot)
    }

    pub(super) fn release(&mut self, spot: Option<Spot>) {
        let Some(spot) = spot else {
            return;
        };
        let spare = self.pages.iter().flatten().count() > 1;
        if let Some(page) = &mut self.pages[spot.page] {
            give(&mut page.free, spot.quads);
            if spare && page.free.first() == Some(&(0..page.room)) {
                self.pages[spot.page] = None;
            }
        }
    }

    pub(super) fn buffer(&self, page: usize) -> &wgpu::Buffer {
        let page = self.pages[page].as_ref();
        &page.expect("spots only name pages that are in use").buffer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freed_ranges_are_joined_and_used_again() {
        let mut free = Vec::from([0..100]);
        let spots: Vec<_> = [30, 20, 50]
            .map(|count| take(&mut free, count).unwrap())
            .into();
        assert_eq!(spots, [0..30, 30..50, 50..100]);
        assert!(free.is_empty() && take(&mut free, 1).is_none());
        give(&mut free, 0..30);
        give(&mut free, 50..100);
        assert_eq!(free, [0..30, 50..100]);
        assert_eq!(take(&mut free, 40), Some(50..90));
        give(&mut free, 30..50);
        assert_eq!(free, [0..50, 90..100]);
        give(&mut free, 50..90);
        assert_eq!(free, Vec::from([0..100]));
    }
}
