//! Захватывает один кадр с вебкамеры и сохраняет как JPEG + PNG.
//!
//! Запуск:
//!     cargo run -p lib_media --example camera_snapshot
//!
//! PNG сохраняется дополнительно — JPEG теряет качество и цвет,
//! а при отладке YUV→RGB конверсии нужен lossless-формат.

#[cfg(target_arch = "wasm32")]
fn main() {
    panic!("Native audio bus example is not supported on wasm32");
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use lib_media::clock::MediaClock;
    use lib_media::vibravidio::core::{OwnedFrame, PixelFormat, VideoConfig};
    use lib_media::vibravidio::devices::Camera;
    use lib_media::vibravidio::ringbuffer;
    use lib_media::video::kind::VideoBus;
    use lib_media::video::source::VideoSource;
    use lib_protocol::{Identity, Slot, Ssrc};
    use lib_thread::Priority;
    use lib_utils::time::Duration;

    const RING: usize = 4;

    /// V4L2 после VIDIOC_STREAMON отдаёт первый осмысленный кадр через
    /// 200-500 ms (экспозиция, sensor warm-up). За это время frames идут,
    /// но subscriber'а ещё нет — он получит только свежие кадры.
    const WARMUP: Duration = Duration::from_secs(1);

    tracing_subscriber::fmt()
        .with_env_filter("info,lib_media=debug,vibravidio=debug")
        .init();

    let timer = MediaClock::new(Duration::from_millis(33), Priority::Critical);

    // --- 1. Камера ---
    let config = VideoConfig::new(640, 480, 30, PixelFormat::Yuyv);
    let (writer, reader) = ringbuffer::create_pair::<RING, OwnedFrame>();

    let mut camera = Camera::new(config)?;

    #[cfg(not(target_arch = "wasm32"))]
    camera.run(
        writer,
        vibravidio::thread::Priority::Critical,
        #[cfg(target_os = "windows")]
        lib_media::vibravidio::thread::MmcssValue::Video,
    )?;
    #[cfg(target_arch = "wasm32")]
    return Err("wasm not supported in this example".into());

    // --- 2. Шина + publisher ---
    let camera_id = Identity(Ssrc(1002), Slot(0));
    let snapshot_id = Identity(Ssrc(9002), Slot(0));

    let bus = VideoBus::spawn();
    let publisher = bus.add_publisher(camera_id)?;

    // --- 3. CameraSource: ringbuffer → VideoFrame → шина ---
    let _camera_handle =
        VideoSource::<RING>::new(camera_id, timer.create_waiter(), reader, publisher).spawn();

    // --- 4. Warmup ---
    std::thread::sleep(WARMUP);

    // --- 5. Subscriber — теперь получит только свежие кадры ---
    let subscriber = bus.add_subscriber(camera_id, snapshot_id)?;
    let frame = subscriber
        .recv()
        .map_err(|e| format!("subscriber.recv: {e:?}"))?;

    eprintln!(
        "got frame #{} {}x{} stride={} {:?} bytes={}",
        frame.seq,
        frame.width,
        frame.height,
        frame.stride,
        frame.format,
        frame.pixels.len(),
    );

    // --- 6. YUYV → RGBA8 ---
    let mut rgba = vec![0u8; (frame.width * frame.height * 4) as usize];
    let n = frame.to_rgba8(&mut rgba);
    if n == 0 {
        return Err(format!("to_rgba8 failed for {:?}", frame.format).into());
    }
    rgba.truncate(n);

    // --- 7. Сохранение ---
    let img = image::RgbaImage::from_raw(frame.width, frame.height, rgba)
        .ok_or("RgbaImage::from_raw: buffer size mismatch")?;

    // JPEG не поддерживает альфу — конвертируем в RGB (альфа у камеры всегда 255).
    let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    rgb.save("camera_snapshot.jpg")?;

    // PNG — lossless, для проверки цветов без артефактов JPEG-сжатия.
    img.save("camera_snapshot.png")?;

    // Сброс камеры. `Drop` у Camera сделает это автоматически, но лучше явно.
    camera.stop();

    println!(
        "✅ saved camera_snapshot.jpg + camera_snapshot.png ({}x{})",
        frame.width, frame.height
    );

    Ok(())
}
