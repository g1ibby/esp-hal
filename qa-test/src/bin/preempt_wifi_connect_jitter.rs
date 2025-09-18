//% FEATURES: esp-radio esp-radio/wifi esp-radio/unstable esp-hal/unstable
//% CHIPS: esp32s3

#![no_std]
#![no_main]

extern crate alloc;

use embassy_executor::Spawner;
use embassy_time::{Duration, Instant, Timer};
use esp_alloc as _;
use esp_backtrace as _;
use esp_hal::timer::timg::TimerGroup;
use esp_println::println;
use esp_radio::{
    Controller,
    wifi::{ClientConfig, Config as WifiConfig, WifiController},
};

esp_bootloader_esp_idf::esp_app_desc!();

// Replace with your SSID/PASSWORD if you want a real connect; for stress, any values are fine.
const SSID: &str = "TEST";
const PASSWORD: &str = "test";

#[embassy_executor::task]
async fn heartbeat_task(sample_period_us: u64) {
    let mut last = Instant::now();
    let period = Duration::from_micros(sample_period_us);
    let expected = period.as_micros();

    let mut max_over_us: u64 = 0;
    let mut late_2ms: u32 = 0;
    let mut late_5ms: u32 = 0;
    let mut late_10ms: u32 = 0;
    let start = last;

    println!(
        "⏱️  Heartbeat {}us, measuring during WiFi start/connect",
        sample_period_us
    );

    loop {
        Timer::after(period).await;
        let now = Instant::now();
        let dt = now.duration_since(last).as_micros();
        last = now;

        if dt > expected {
            let over = dt - expected;
            if over > max_over_us {
                max_over_us = over;
            }
            if over >= 10_000 {
                late_10ms += 1;
            } else if over >= 5_000 {
                late_5ms += 1;
            } else if over >= 2_000 {
                late_2ms += 1;
            }
        }

        if now.duration_since(start).as_millis() >= 8_000 {
            let suspected = max_over_us >= 2_000 || late_5ms > 0 || late_10ms > 0;
            println!(
                "📊 Heartbeat: max={} us, >2ms={}, >5ms={}, >10ms={} => {}",
                max_over_us,
                late_2ms,
                late_5ms,
                late_10ms,
                if suspected {
                    "REGRESSION SUSPECTED"
                } else {
                    "OK"
                }
            );
            // Slow down after initial window
            loop {
                Timer::after(Duration::from_millis(1000)).await;
            }
        }
    }
}

#[esp_hal_embassy::main]
async fn main(spawner: Spawner) {
    // Logging
    esp_println::logger::init_logger_from_env();

    // Heap for scheduler and radio
    esp_alloc::heap_allocator!(size: 64 * 1024);

    // Peripherals and Embassy timebase
    let peripherals = esp_hal::init(esp_hal::Config::default());
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_hal_embassy::init(timg0.timer0);

    // Preempt scheduler
    let timg1 = TimerGroup::new(peripherals.TIMG1);
    esp_preempt::start(timg1.timer0);

    // WiFi controller (no network stack)
    let esp_radio_ctrl = &*{
        static CELL: static_cell::StaticCell<Controller<'static>> = static_cell::StaticCell::new();
        CELL.uninit().write(esp_radio::init().unwrap())
    };
    let (mut controller, _ifs) =
        esp_radio::wifi::new(&esp_radio_ctrl, peripherals.WIFI, Default::default()).unwrap();

    // Heartbeat task
    spawner.spawn(heartbeat_task(500)).ok();

    // Start and connect asynchronously
    let client_cfg = WifiConfig::Client(
        ClientConfig::default()
            .with_ssid(SSID.into())
            .with_password(PASSWORD.into()),
    );
    controller.set_config(&client_cfg).unwrap();
    println!("📡 Starting WiFi...");
    controller.start_async().await.unwrap();
    println!("✅ WiFi started");
    println!("🔗 Connecting to WiFi network: {}", SSID);
    let _ = controller.connect_async().await; // OK if it fails; we only care about scheduler jitter
    println!("📶 WiFi connect attempt finished");

    loop {
        Timer::after(Duration::from_secs(1)).await;
    }
}
