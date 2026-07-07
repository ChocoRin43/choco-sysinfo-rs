use axum::{Json, Router, extract::State, response::Html, routing::get};
use chrono::Local;
use serde::Serialize;
use std::sync::{Arc, Mutex};
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, Networks, RefreshKind, System};

#[derive(Serialize, Clone)]
struct SystemMetrics {
    timestamp: String,
    cpu_usage: f32,
    ram_total: u64,
    ram_used: u64,
    ram_usage: f32,
    network_rx: u64, // bytes per second
    network_tx: u64, // bytes per second
    network_total_rx: u64,
    network_total_tx: u64,
}

struct AppState {
    sys: Mutex<System>,
    networks: Mutex<Networks>,
    last_refresh_ms: Mutex<u64>, // timestamp of last refresh in milliseconds
}

async fn get_metrics(State(state): State<Arc<AppState>>) -> Json<SystemMetrics> {
    let mut sys = state.sys.lock().unwrap();
    let mut networks = state.networks.lock().unwrap();

    // Refresh data
    sys.refresh_cpu_specifics(CpuRefreshKind::everything());
    sys.refresh_memory_specifics(MemoryRefreshKind::everything());
    networks.refresh();

    let cpu_usage = sys.global_cpu_usage();
    let ram_total = sys.total_memory();
    let ram_used = sys.used_memory();
    let ram_usage = if ram_total > 0 {
        (ram_used as f64 / ram_total as f64 * 100.0) as f32
    } else {
        0.0
    };

    // Network: received()/transmitted() = bytes since last refresh (delta)
    // Network: total_received()/total_transmitted() = cumulative total bytes
    let delta_rx: u64 = networks.iter().map(|(_, net)| net.received()).sum();
    let delta_tx: u64 = networks.iter().map(|(_, net)| net.transmitted()).sum();

    let total_rx: u64 = networks.iter().map(|(_, net)| net.total_received()).sum();
    let total_tx: u64 = networks.iter().map(|(_, net)| net.total_transmitted()).sum();

    // Calculate speed: delta bytes / elapsed time since last refresh
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;

    let mut last_ms = state.last_refresh_ms.lock().unwrap();
    let elapsed_secs = if *last_ms > 0 {
        ((now_ms - *last_ms) as f64 / 1000.0).max(0.1)
    } else {
        1.0 // first call, avoid division issues
    };
    *last_ms = now_ms;

    let rx_per_sec = (delta_rx as f64 / elapsed_secs) as u64;
    let tx_per_sec = (delta_tx as f64 / elapsed_secs) as u64;

    let metrics = SystemMetrics {
        timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        cpu_usage,
        ram_total,
        ram_used,
        ram_usage,
        network_rx: rx_per_sec,
        network_tx: tx_per_sec,
        network_total_rx: total_rx,
        network_total_tx: total_tx,
    };

    Json(metrics)
}

async fn serve_dashboard() -> Html<String> {
    Html(include_str!("../dashboard.html").to_string())
}

#[tokio::main]
async fn main() {
    let sys = System::new_with_specifics(RefreshKind::everything());
    let networks = Networks::new_with_refreshed_list();

    let state = Arc::new(AppState {
        sys: Mutex::new(sys),
        networks: Mutex::new(networks),
        last_refresh_ms: Mutex::new(0),
    });

    let app = Router::new()
        .route("/", get(serve_dashboard))
        .route("/api/metrics", get(get_metrics))
        .with_state(state);

    println!("🚀 Monitoring Server started on → http://127.0.0.1:3000");
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
