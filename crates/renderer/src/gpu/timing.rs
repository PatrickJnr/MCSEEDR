use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

const PASSES: u32 = 24;
const IDLE: u8 = 0;
const COPIED: u8 = 1;
const MAPPING: u8 = 2;
const READY: u8 = 3;

pub(super) struct Timing {
    queries: Option<(wgpu::QuerySet, wgpu::Buffer, wgpu::Buffer)>,
    period: f32,
    state: Arc<AtomicU8>,
    labels: Vec<&'static str>,
    pending: Vec<&'static str>,
    pub(super) passes: Vec<(&'static str, f32)>,
}

impl Timing {
    pub(super) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: u64::from(PASSES) * 16,
                usage: wgpu::BufferUsages::COPY_DST | usage,
                mapped_at_creation: false,
            })
        };
        let supported = device.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let queries = supported.then(|| {
            let set = device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("pass times"),
                ty: wgpu::QueryType::Timestamp,
                count: PASSES * 2,
            });
            let resolve = wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC;
            (
                set,
                buffer("pass times", resolve),
                buffer("pass times read", wgpu::BufferUsages::MAP_READ),
            )
        });
        Self {
            queries,
            period: queue.get_timestamp_period(),
            state: Arc::new(AtomicU8::new(IDLE)),
            labels: Vec::new(),
            pending: Vec::new(),
            passes: Vec::new(),
        }
    }

    pub(super) fn begin(&mut self) {
        self.labels.clear();
        let Some((_, _, read)) = &self.queries else {
            return;
        };
        match self.state.load(Ordering::Acquire) {
            COPIED => {
                self.state.store(MAPPING, Ordering::Release);
                let state = self.state.clone();
                read.slice(..)
                    .map_async(wgpu::MapMode::Read, move |result| {
                        let next = if result.is_ok() { READY } else { IDLE };
                        state.store(next, Ordering::Release);
                    });
            }
            READY => {
                if let Ok(data) = read.slice(..).get_mapped_range() {
                    let times: &[u64] = bytemuck::cast_slice(&data);
                    let spans = self.pending.iter().zip(times.as_chunks::<2>().0);
                    self.passes = spans
                        .map(|(label, [start, end])| {
                            let ticks = end.saturating_sub(*start) as f32;
                            (*label, ticks * self.period * 1e-6)
                        })
                        .collect();
                }
                read.unmap();
                self.state.store(IDLE, Ordering::Release);
            }
            _ => {}
        }
    }

    pub(super) fn pass(
        &mut self,
        label: &'static str,
    ) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        let (query_set, _, _) = self.queries.as_ref()?;
        let index = self.labels.len() as u32 * 2;
        if index >= PASSES * 2 {
            return None;
        }
        self.labels.push(label);
        Some(wgpu::RenderPassTimestampWrites {
            query_set,
            beginning_of_pass_write_index: Some(index),
            end_of_pass_write_index: Some(index + 1),
        })
    }

    pub(super) fn finish(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some((set, resolve, read)) = &self.queries else {
            return;
        };
        if self.labels.is_empty() || self.state.load(Ordering::Acquire) != IDLE {
            return;
        }
        let count = self.labels.len() as u32 * 2;
        encoder.resolve_query_set(set, 0..count, resolve, 0);
        encoder.copy_buffer_to_buffer(resolve, 0, read, 0, u64::from(count) * 8);
        self.pending.clone_from(&self.labels);
        self.state.store(COPIED, Ordering::Release);
    }
}
