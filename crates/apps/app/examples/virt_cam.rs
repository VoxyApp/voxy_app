use lib_media::{clock::MediaClock, thread::Priority};
use lib_utils::time::{Duration, Instant};
use virtualcam::{Camera, PixelFormat};

/// HSV → RGB. `h` в диапазоне [0.0, 1.0), `s` и `v` — [0.0, 1.0].
const fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let i = (h * 6.0).floor() as i32;
    let f = h * 6.0 - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        5 => (v, p, q),
        _ => unreachable!(),
    };
    ((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

#[cfg(target_arch = "wasm32")]
fn main() {
    panic!("Native audio bus example is not supported on wasm32");
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    const WIDTH: usize = 640;
    const HEIGHT: usize = 480;
    const FPS: f64 = 60.0;

    // Скорость сдвига радуги: 0.3 полных цикла в секунду →
    // один оборот ~3.33 сек. Независимо от FPS.
    const HUE_SPEED: f32 = 0.3;

    let frame_duration = Duration::from_secs_f64(1.0 / FPS);

    let clock = MediaClock::new(frame_duration, Priority::Critical);
    let waiter = clock.create_waiter();

    let mut camera = Camera::builder(WIDTH as u32, HEIGHT as u32, FPS)
        .format(PixelFormat::RGB)
        .print_fps(true)
        .build()?;

    println!("Виртуальная камера создана. Отправка кадров...");
    println!("Теперь запустите ваше приложение vibravidio и выберите камеру.");

    let mut frame = [0u8; WIDTH * HEIGHT * 3];
    let start = Instant::now();

    while waiter.wait_for_tick() {
        // Phase — общий сдвиг радуги по горизонтали, растёт со временем.
        let phase = (start.elapsed().as_secs_f32() * HUE_SPEED).rem_euclid(1.0);

        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let idx = (y * WIDTH + x) * 3;
                // Горизонтальная координата превращается в hue,
                // к которому прибавлен сдвиг phase → радуга «едет» влево.
                let h = (x as f32 / WIDTH as f32 + phase).rem_euclid(1.0);
                let (r, g, b) = hsv_to_rgb(h, 1.0, 1.0);
                frame[idx] = r;
                frame[idx + 1] = g;
                frame[idx + 2] = b;
            }
        }

        camera.send(&frame)?;
    }

    clock.stop();
    Ok(())
}
