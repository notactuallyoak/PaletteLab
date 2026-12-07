use crate::quantizer::{DitherMethod, ImageQuantizer};
use eframe::egui;
use image::RgbImage;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
        Arc,
    },
    thread,
    time::Instant,
};

pub struct RenderOutput {
    pub image: RgbImage,
    pub elapsed_ms: u128,
}

#[derive(Default)]
pub struct RenderWorker {
    is_busy: bool,
    status_message: String,
    cancel_flag: Option<Arc<AtomicBool>>,
    receiver: Option<Receiver<RenderOutput>>,
}

impl RenderWorker {
    pub fn is_busy(&self) -> bool {
        self.is_busy
    }

    pub fn status_message(&self) -> &str {
        &self.status_message
    }

    pub fn start(
        &mut self,
        ctx: &egui::Context,
        src: Arc<RgbImage>,
        num_colors: usize,
        method: DitherMethod,
    ) {
        if let Some(ref prev_cancel) = self.cancel_flag {
            prev_cancel.store(true, Ordering::Relaxed);
        }

        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(cancel.clone());
        self.is_busy = true;
        self.status_message = format!("Processing {}...", method.hyphen_label());

        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        let ctx_clone = ctx.clone();

        thread::spawn(move || {
            let start = Instant::now();
            if let Some(image) = ImageQuantizer::process(&src, num_colors, method, &cancel) {
                let _ = tx.send(RenderOutput {
                    image,
                    elapsed_ms: start.elapsed().as_millis(),
                });
                ctx_clone.request_repaint();
            }
        });
    }

    pub fn poll(&mut self) -> Option<RenderOutput> {
        let rx = self.receiver.as_ref()?;
        if let Ok(output) = rx.try_recv() {
            self.is_busy = false;
            Some(output)
        } else {
            None
        }
    }
}