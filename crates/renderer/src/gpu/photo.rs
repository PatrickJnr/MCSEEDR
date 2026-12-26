use super::{FrameGlobals, RenderChunk, VoxelRenderer};
use crate::actors::ClipOf;
use mcseedr_core::AtlasImage;
use std::sync::mpsc;
use std::task::{Context, Poll, Waker};
use wgpu::{ErrorFilter, MapMode, PollType};

const EXPOSURES: u32 = 8;

pub struct Photo {
    device: wgpu::Device,
    buffer: wgpu::Buffer,
    stride: u32,
    pub size: [u32; 2],
}

impl Photo {
    pub fn read(self) -> Result<Vec<u8>, String> {
        let (tell, told) = mpsc::channel();
        self.buffer.slice(..).map_async(MapMode::Read, move |done| {
            let _ = tell.send(done);
        });
        let waited = self.device.poll(PollType::wait_indefinitely());
        waited.map_err(|err| err.to_string())?;
        let mapped = told.recv().map_err(|err| err.to_string())?;
        mapped.map_err(|err| err.to_string())?;
        let data = self.buffer.slice(..).get_mapped_range();
        let data = data.map_err(|err| err.to_string())?;
        let row = self.size[0] as usize * 4;
        let rows = data.chunks(self.stride as usize);
        Ok(rows.flat_map(|line| &line[..row]).copied().collect())
    }
}

fn now<T>(future: impl Future<Output = Option<T>>) -> Option<T> {
    let mut context = Context::from_waker(Waker::noop());
    match std::pin::pin!(future).poll(&mut context) {
        Poll::Ready(value) => value,
        Poll::Pending => None,
    }
}

impl VoxelRenderer {
    pub fn photograph(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &FrameGlobals,
        chunks: &[RenderChunk],
        atlas: Option<&AtlasImage>,
        clip_of: ClipOf<'_>,
    ) -> Result<Photo, String> {
        let invalid = device.push_error_scope(ErrorFilter::Validation);
        let memory = device.push_error_scope(ErrorFilter::OutOfMemory);
        let mut copy = None;
        for part in 1..=EXPOSURES {
            let descriptor = wgpu::CommandEncoderDescriptor::default();
            let mut encoder = device.create_command_encoder(&descriptor);
            let stats = self.render(device, queue, &mut encoder, view, chunks, atlas, clip_of);
            if part == EXPOSURES && stats.ready {
                copy = self.copy_viewport_to_buffer(device, &mut encoder);
            }
            queue.submit([encoder.finish()]);
        }
        self.targets = None;
        if now(memory.pop()).is_some() {
            return Err("The graphics card has not enough memory for this size".to_string());
        }
        if let Some(error) = now(invalid.pop()) {
            return Err(error.to_string());
        }
        let (buffer, size, stride) = copy.ok_or("The view is still being prepared")?;
        Ok(Photo {
            device: device.clone(),
            buffer,
            stride,
            size,
        })
    }
}
