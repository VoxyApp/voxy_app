//! Database performance benchmarks.

use std::time::{Duration, Instant};

use chrono::Utc;
use lib_crypto::random::{self, RngExt};
use lib_protocol::identifiers::{IdUuid, TenantId, UserId};
use lib_protocol::{Flags, Region, TrustLevel};
use sqlx::PgPool;

use crate::db::repos::{TenantRepo, UserRepo};
use crate::domain;
use crate::error::Result;

const DEFAULT_ITERATIONS: usize = 5_000;
const PERCENTILES: &[f64] = &[0.50, 0.95, 0.99, 0.999];

// =========================================================================
// Macro: run N iterations of a block, print report
// =========================================================================

macro_rules! bench_block {
    ($name:expr, $iterations:expr, $body:block) => {{
        let iterations: usize = $iterations;
        let name: &str = $name;

        // Warm-up
        let warmup = 100.min(iterations / 10).max(1);
        for _ in 0..warmup {
            $body;
        }

        // Measure
        let mut samples: Vec<Duration> = Vec::with_capacity(iterations);
        let overall_start = Instant::now();
        for _ in 0..iterations {
            let t = Instant::now();
            $body;
            samples.push(t.elapsed());
        }
        let overall = overall_start.elapsed();
        samples.sort_unstable();

        // Stats
        let mean = samples.iter().map(|d| d.as_nanos()).sum::<u128>() / samples.len() as u128;
        let min = samples.first().copied().unwrap_or_default();
        let max = samples.last().copied().unwrap_or_default();
        let p = |q: f64| -> Duration {
            let idx = ((samples.len() as f64 - 1.0) * q).round() as usize;
            samples[idx]
        };
        let throughput = iterations as f64 / overall.as_secs_f64();

        // Print
        println!();
        println!("▶ {}", name);
        println!(
            "  iterations: {}   throughput: {:.0} op/s",
            iterations, throughput
        );
        println!(
            "  min: {:>8}   mean: {:>8}   max: {:>8}",
            fmt_us(min),
            fmt_us(Duration::from_nanos(mean as u64)),
            fmt_us(max),
        );
        let mut pcts = String::new();
        for (i, q) in PERCENTILES.iter().enumerate() {
            if i > 0 {
                pcts.push_str("   ");
            }
            pcts.push_str(&format!("p{:.1}: {}", q * 100.0, fmt_us(p(*q))));
        }
        println!("  {}", pcts);
        println!("  total: {:?}", overall);
    }};
}

// =========================================================================
// Entry point
// =========================================================================

pub async fn run(pool: &PgPool) -> Result<()> {
    let iterations = std::env::var("DB_BENCH_ITERATIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_ITERATIONS);

    println!();
    println!("═══════════════════════════════════════════════════════════════════");
    println!("  DB benchmark — {} iterations per operation", iterations);
    println!("═══════════════════════════════════════════════════════════════════");

    // ---------- setup ----------
    let subdomain = format!("bench-{}", random::rng().random::<u32>());
    let tenant_id = TenantRepo::insert(pool, &subdomain, "Bench Tenant", None).await?;

    let user_count = 100usize;
    let mut user_ids = Vec::with_capacity(user_count);
    for i in 0..user_count {
        let u = domain::User {
            id: UserId::now_v7(),
            tenant_id,
            username: format!("bench-user-{:04}", i),
            emails: vec![format!("user{}@bench.local", i)],
            pwd_hash: Some("$argon2id$fake".into()),
            pwd_salt: None,
            roles: vec!["user".into()],
            region: Region::Russia,
            trust_level: lib_protocol::TrustLevel::User,
            flags: Flags::EMAIL_VERIFIED,
            is_active: true,
            is_deleted: false,
            created_at: Utc::now(),
            updated_at: Some(Utc::now()),
            deleted_at: None,
            deleted_by: None,
        };
        user_ids.push(u.id);
        UserRepo::insert(pool, &u).await?;
    }

    let mut inserted_ids: Vec<UserId> = Vec::new();

    // ---------- benchmarks ----------
    bench_block!("SELECT by id (UUID, PK)", iterations, {
        let mut rng = random::rng();
        let id = user_ids[rng.random_range(0..user_ids.len())];
        let _ = UserRepo::find_by_id(pool, id).await?;
    });

    bench_block!("SELECT by (tenant, username)", iterations, {
        let mut rng = random::rng();
        let i = rng.random_range(0..user_count);
        let name = format!("bench-user-{:04}", i);
        let _ = UserRepo::find_by_username(pool, tenant_id, &name).await?;
    });

    bench_block!("SELECT list_by_tenant (100 rows)", iterations / 10, {
        let _ = UserRepo::list_by_tenant(pool, tenant_id).await?;
    });

    let insert_iterations = iterations.min(2_000);
    bench_block!("INSERT user", insert_iterations, {
        let u = domain::User {
            id: UserId::now_v7(),
            tenant_id,
            username: format!("bench-ins-{}", UserId::now_v7()),
            emails: vec![],
            pwd_hash: Some("$argon2id$fake".into()),
            pwd_salt: None,
            roles: vec!["user".into()],
            region: Region::Russia,
            trust_level: lib_protocol::TrustLevel::User,
            flags: Flags::EMAIL_VERIFIED,
            is_active: true,
            is_deleted: false,
            created_at: Utc::now(),
            updated_at: Some(Utc::now()),
            deleted_at: None,
            deleted_by: None,
        };
        inserted_ids.push(u.id);
        UserRepo::insert(pool, &u).await?;
    });

    bench_block!("UPDATE user (set is_active)", iterations.min(2_000), {
        let mut rng = random::rng();
        let id = user_ids[rng.random_range(0..user_ids.len())];
        UserRepo::set_active(pool, id, rng.random_bool(0.5)).await?;
    });

    let delete_targets: Vec<UserId> = inserted_ids.iter().take(1_000).copied().collect();
    bench_block!("UPDATE user (soft delete)", delete_targets.len(), {
        let mut rng = random::rng();
        let id = delete_targets[rng.random_range(0..delete_targets.len())];
        UserRepo::soft_delete(pool, id, id).await.ok();
    });

    // ---------- cleanup ----------
    sqlx::query!(
        "DELETE FROM users WHERE tenant_id = $1",
        tenant_id.as_u32() as i64
    )
    .execute(pool)
    .await?;
    sqlx::query!(
        "DELETE FROM tenants WHERE id = $1",
        tenant_id.as_u32() as i64
    )
    .execute(pool)
    .await?;

    println!("═══════════════════════════════════════════════════════════════════");
    println!();
    Ok(())
}

fn fmt_us(d: Duration) -> String {
    let us = d.as_secs_f64() * 1_000_000.0;
    if us < 10.0 {
        format!("{:.2} µs", us)
    } else if us < 1_000.0 {
        format!("{:.1} µs", us)
    } else if us < 1_000_000.0 {
        format!("{:.2} ms", us / 1000.0)
    } else {
        format!("{:.2} s", us / 1_000_000.0)
    }
}
