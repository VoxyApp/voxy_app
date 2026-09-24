#[cfg(test)]
mod benchmarks {
    use crate::{
        hash::{Blake3Hash, Sha256Hash},
        secret::Secret32,
    };

    use super::*;
    use std::time::{Duration, Instant};

    struct BenchResult {
        name: String,
        size: usize,
        sha256_time: Duration,
        blake3_time: Duration,
        sha256_ops: f64,
        blake3_ops: f64,
    }

    impl BenchResult {
        fn print_table(results: &[BenchResult]) {
            println!("\n📊 СРАВНЕНИЕ SHA256 vs BLAKE3");
            println!(
                "┌──────────────┬──────────┬──────────────────┬──────────────────┬──────────┐"
            );
            println!("│ Размер       │ Операция │ SHA256          │ BLAKE3          │ Ускорение │");
            println!(
                "├──────────────┼──────────┼──────────────────┼──────────────────┼──────────┤"
            );

            for r in results {
                let speedup = r.sha256_time.as_nanos() as f64 / r.blake3_time.as_nanos() as f64;
                let sha256_time = format!("{:6.2} ns", r.sha256_time.as_nanos());
                let blake3_time = format!("{:6.2} ns", r.blake3_time.as_nanos());
                let speedup_str = if speedup > 1.0 {
                    format!("🚀 {:.1}x", speedup)
                } else {
                    format!("🐢 {:.1}x", 1.0 / speedup)
                };

                println!(
                    "│ {:12} │ {:8} │ {:16} │ {:16} │ {:8} │",
                    r.size, r.name, sha256_time, blake3_time, speedup_str
                );
            }

            println!(
                "└──────────────┴──────────┴──────────────────┴──────────────────┴──────────┘"
            );
            println!("\n📈 ОПЕРАЦИЙ В СЕКУНДУ:");
            println!("┌──────────────┬──────────────────┬──────────────────┐");
            println!("│ Размер       │ SHA256 ops/sec   │ BLAKE3 ops/sec   │");
            println!("├──────────────┼──────────────────┼──────────────────┤");

            for r in results {
                println!(
                    "│ {:12} │ {:16.0} │ {:16.0} │",
                    r.size, r.sha256_ops, r.blake3_ops
                );
            }

            println!("└──────────────┴──────────────────┴──────────────────┘");
        }
    }

    // Тест 1: Маленькие данные (32 байта - как refresh secret)
    #[test]
    fn bench_small_data() {
        println!("\n🔬 ТЕСТ 1: МАЛЕНЬКИЕ ДАННЫЕ (32 байта - refresh secret)");

        let secret = Secret32::from_bytes([42u8; 32]);
        let iterations = 1_000_000;

        // SHA256
        let start = Instant::now();
        for _ in 0..iterations {
            let _ = Sha256Hash::from_secret(&secret);
        }
        let sha256_duration = start.elapsed();

        // BLAKE3
        let start = Instant::now();
        for _ in 0..iterations {
            let _ = Blake3Hash::from_secret(&secret);
        }
        let blake3_duration = start.elapsed();

        println!("\n📊 Результаты ({} итераций):", iterations);
        println!(
            "   SHA256:  {:?} (среднее {:?})",
            sha256_duration,
            sha256_duration / iterations as u32
        );
        println!(
            "   BLAKE3:  {:?} (среднее {:?})",
            blake3_duration,
            blake3_duration / iterations as u32
        );

        let speedup = sha256_duration.as_nanos() as f64 / blake3_duration.as_nanos() as f64;
        println!("   Ускорение: {:.2}x", speedup);
    }

    // Тест 2: Средние данные (1 KB - как code_verifier)
    #[test]
    fn bench_medium_data() {
        println!("\n🔬 ТЕСТ 2: СРЕДНИЕ ДАННЫЕ (1 KB - code_verifier)");

        let data: Vec<u8> = (0..1024).map(|i| (i % 256) as u8).collect();
        let data_array: [u8; 1024] = data.try_into().unwrap();
        let iterations = 100_000;

        // SHA256 (через обычный хэш, не структуру)
        use sha2::{Digest, Sha256};
        let start = Instant::now();
        for _ in 0..iterations {
            let mut hasher = Sha256::new();
            hasher.update(&data_array);
            let _hash: [u8; 32] = hasher.finalize().into();
        }
        let sha256_duration = start.elapsed();

        // BLAKE3
        let start = Instant::now();
        for _ in 0..iterations {
            let _hash = blake3::hash(&data_array);
        }
        let blake3_duration = start.elapsed();

        println!("\n📊 Результаты ({} итераций):", iterations);
        println!(
            "   SHA256:  {:?} (среднее {:?})",
            sha256_duration,
            sha256_duration / iterations as u32
        );
        println!(
            "   BLAKE3:  {:?} (среднее {:?})",
            blake3_duration,
            blake3_duration / iterations as u32
        );

        let speedup = sha256_duration.as_nanos() as f64 / blake3_duration.as_nanos() as f64;
        println!("   Ускорение: {:.2}x", speedup);
    }

    // Тест 3: Большие данные (1 MB - как файл)
    #[test]
    fn bench_large_data() {
        println!("\n🔬 ТЕСТ 3: БОЛЬШИЕ ДАННЫЕ (1 MB - как файл)");

        let data: Vec<u8> = (0..1024 * 1024).map(|i| (i % 256) as u8).collect();
        let iterations = 100;

        // SHA256
        use sha2::{Digest, Sha256};
        let start = Instant::now();
        for _ in 0..iterations {
            let mut hasher = Sha256::new();
            hasher.update(&data);
            let _hash: [u8; 32] = hasher.finalize().into();
        }
        let sha256_duration = start.elapsed();

        // BLAKE3
        let start = Instant::now();
        for _ in 0..iterations {
            let _hash = blake3::hash(&data);
        }
        let blake3_duration = start.elapsed();

        println!("\n📊 Результаты ({} итераций):", iterations);
        println!(
            "   SHA256:  {:?} (среднее {:?})",
            sha256_duration,
            sha256_duration / iterations as u32
        );
        println!(
            "   BLAKE3:  {:?} (среднее {:?})",
            blake3_duration,
            blake3_duration / iterations as u32
        );

        let speedup = sha256_duration.as_nanos() as f64 / blake3_duration.as_nanos() as f64;
        println!("   Ускорение: {:.2}x", speedup);
    }

    // Тест 4: Сравнение verify() для обоих типов
    #[test]
    fn bench_verify() {
        println!("\n🔬 ТЕСТ 4: VERIFY (сравнение двух хэшей)");

        let secret = Secret32::from_bytes([42u8; 32]);
        let wrong = Secret32::from_bytes([43u8; 32]);

        let sha_hash = Sha256Hash::from_secret(&secret);
        let blake_hash = Blake3Hash::from_secret(&secret);

        let iterations = 1_000_000;

        // SHA256 verify
        let start = Instant::now();
        for i in 0..iterations {
            let test_secret = if i % 2 == 0 { &secret } else { &wrong };
            let _ = sha_hash.verify(test_secret);
        }
        let sha256_duration = start.elapsed();

        // BLAKE3 verify
        let start = Instant::now();
        for i in 0..iterations {
            let test_secret = if i % 2 == 0 { &secret } else { &wrong };
            let _ = blake_hash.verify(test_secret);
        }
        let blake3_duration = start.elapsed();

        println!("\n📊 Результаты ({} итераций):", iterations);
        println!(
            "   SHA256 verify:  {:?} (среднее {:?})",
            sha256_duration,
            sha256_duration / iterations as u32
        );
        println!(
            "   BLAKE3 verify:  {:?} (среднее {:?})",
            blake3_duration,
            blake3_duration / iterations as u32
        );

        let speedup = sha256_duration.as_nanos() as f64 / blake3_duration.as_nanos() as f64;
        println!("   Ускорение: {:.2}x", speedup);
    }

    // Тест 5: Сравнение ct_eq()
    #[test]
    fn bench_ct_eq() {
        println!("\n🔬 ТЕСТ 5: CONSTANT-TIME COMPARISON");

        let secret = Secret32::from_bytes([42u8; 32]);
        let sha_hash = Sha256Hash::from_secret(&secret);
        let blake_hash = Blake3Hash::from_secret(&secret);
        let iterations = 10_000_000;

        // SHA256 ct_eq
        let start = Instant::now();
        for _ in 0..iterations {
            let _ = sha_hash.ct_eq(&sha_hash);
        }
        let sha256_duration = start.elapsed();

        // BLAKE3 ct_eq
        let start = Instant::now();
        for _ in 0..iterations {
            let _ = blake_hash.ct_eq(&blake_hash);
        }
        let blake3_duration = start.elapsed();

        println!("\n📊 Результаты ({} итераций):", iterations);
        println!(
            "   SHA256 ct_eq:  {:?} (среднее {:?})",
            sha256_duration,
            sha256_duration / iterations as u32
        );
        println!(
            "   BLAKE3 ct_eq:  {:?} (среднее {:?})",
            blake3_duration,
            blake3_duration / iterations as u32
        );

        // ct_eq должна быть одинаковой (оба используют as_bytes())
        println!("   (должно быть одинаково - оба используют as_bytes())");
    }

    // Главный тест со всеми сравнениями
    #[test]
    fn full_comparison() {
        println!("\n{}", "=".repeat(80));
        println!("🚀 ПОЛНОЕ СРАВНЕНИЕ SHA256Hash vs Blake3Hash");
        println!("{}", "=".repeat(80));

        let mut results = Vec::new();

        // Тест 1: from_secret (32 байта)
        {
            let secret = Secret32::from_bytes([42u8; 32]);
            let iterations = 1_000_000;

            let start = Instant::now();
            for _ in 0..iterations {
                std::hint::black_box(Sha256Hash::from_secret(&secret));
            }
            let sha256_time = start.elapsed() / iterations as u32;

            let start = Instant::now();
            for _ in 0..iterations {
                std::hint::black_box(Blake3Hash::from_secret(&secret));
            }
            let blake3_time = start.elapsed() / iterations as u32;

            results.push(BenchResult {
                name: "from_secret".to_string(),
                size: 32,
                sha256_time,
                blake3_time,
                sha256_ops: 1.0 / sha256_time.as_secs_f64(),
                blake3_ops: 1.0 / blake3_time.as_secs_f64(),
            });
        }

        // Тест 2: verify (32 байта)
        {
            let secret = Secret32::from_bytes([42u8; 32]);
            let wrong = Secret32::from_bytes([43u8; 32]);
            let sha_hash = Sha256Hash::from_secret(&secret);
            let blake_hash = Blake3Hash::from_secret(&secret);
            let iterations = 1_000_000;

            let start = Instant::now();
            for i in 0..iterations {
                let test = if i % 2 == 0 { &secret } else { &wrong };
                std::hint::black_box(sha_hash.verify(test));
            }
            let sha256_time = start.elapsed() / iterations as u32;

            let start = Instant::now();
            for i in 0..iterations {
                let test = if i % 2 == 0 { &secret } else { &wrong };
                std::hint::black_box(blake_hash.verify(test));
            }
            let blake3_time = start.elapsed() / iterations as u32;

            results.push(BenchResult {
                name: "verify".to_string(),
                size: 32,
                sha256_time,
                blake3_time,
                sha256_ops: 1.0 / sha256_time.as_secs_f64(),
                blake3_ops: 1.0 / blake3_time.as_secs_f64(),
            });
        }

        // Тест 3: as_bytes() (zero-copy)
        {
            let secret = Secret32::from_bytes([42u8; 32]);
            let sha_hash = Sha256Hash::from_secret(&secret);
            let blake_hash = Blake3Hash::from_secret(&secret);
            let iterations = 10_000_000;

            let start = Instant::now();
            for _ in 0..iterations {
                std::hint::black_box(sha_hash.as_bytes());
            }
            let sha256_time = start.elapsed() / iterations as u32;

            let start = Instant::now();
            for _ in 0..iterations {
                std::hint::black_box(blake_hash.as_bytes());
            }
            let blake3_time = start.elapsed() / iterations as u32;

            results.push(BenchResult {
                name: "as_bytes".to_string(),
                size: 32,
                sha256_time,
                blake3_time,
                sha256_ops: 1.0 / sha256_time.as_secs_f64(),
                blake3_ops: 1.0 / blake3_time.as_secs_f64(),
            });
        }

        BenchResult::print_table(&results);
    }
}
