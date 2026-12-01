use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tekconnect_server::clock::{Clock, SystemClock};
use tekconnect_server::config::Config;
use tekconnect_server::db::{self, Db};
use tekconnect_server::log::{Logger, StderrSink};
use tekconnect_server::{purge, router, AppState};

/// `tekconnect-server healthcheck`: the container's healthcheck (the image has no shell
/// and no curl). Asks `/healthz` on the listening address, exits 0 on `200`.
fn healthcheck() -> ! {
    use std::io::{Read, Write};
    let bind = std::env::var("TEKCONNECT_BIND").unwrap_or_else(|_| "127.0.0.1:8787".into());
    let port = bind.rsplit(':').next().unwrap_or("8787");
    let ok = (|| -> std::io::Result<bool> {
        let addr = format!("127.0.0.1:{port}").parse().map_err(|_| std::io::ErrorKind::InvalidInput)?;
        let mut s = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
        s.set_read_timeout(Some(Duration::from_secs(3)))?;
        s.write_all(b"GET /healthz HTTP/1.0\r\nHost: localhost\r\n\r\n")?;
        let mut buf = [0u8; 64];
        let n = s.read(&mut buf)?;
        Ok(buf[..n].starts_with(b"HTTP/1.0 200") || buf[..n].starts_with(b"HTTP/1.1 200"))
    })()
    .unwrap_or(false);
    std::process::exit(if ok { 0 } else { 1 })
}

#[tokio::main]
async fn main() {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        healthcheck();
    }
    let log = Logger::new(Arc::new(StderrSink));
    let cfg = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            log.error(&e);
            std::process::exit(2);
        }
    };
    let conn = match db::open(&cfg.db_path) {
        Ok(c) => c,
        Err(e) => {
            log.error(&format!("base de données : {e}"));
            std::process::exit(1);
        }
    };
    if let Err(e) = db::limit_size(&conn, cfg.db_max_bytes) {
        log.error(&format!("base de données : {e}"));
        std::process::exit(1);
    }
    let bind = cfg.bind;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let shell_dir = cfg.shell_dir.clone();
    let mut state = AppState::new(cfg, Db::new(conn), clock.clone(), log.clone());
    // The phone's page: served only if every listed file matches its SHA-256.
    if let Some(dir) = shell_dir {
        match tekconnect_server::shell::Shell::load(&dir) {
            Ok(s) => {
                log.info(&format!("page du téléphone {} (sha256 {})", s.version, s.sha256));
                state = state.with_shell(s);
            }
            Err(e) => {
                log.error(&format!("page du téléphone refusée : {e}"));
                std::process::exit(1);
            }
        }
    }

    // Purge every minute.
    let (db, plog) = (state.db.clone(), log.clone());
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        loop {
            tick.tick().await;
            let now = clock.now();
            match db.call(move |c| Ok(purge::purge(c, now)?)).await {
                Ok(p) if p != purge::Purged::default() => plog.info(&format!("purge {p:?}")),
                Ok(_) => {}
                Err(e) => plog.error(&format!("purge: {e:?}")),
            }
        }
    });

    let listener = match tokio::net::TcpListener::bind(bind).await {
        Ok(l) => l,
        Err(e) => {
            log.error(&format!("écoute sur {bind} : {e}"));
            std::process::exit(1);
        }
    };
    log.info(&format!("TekConnect Cloud (alpha) écoute sur {bind}"));
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
    if let Err(e) = axum::serve(listener, app).with_graceful_shutdown(shutdown()).await {
        log.error(&format!("serveur : {e}"));
    }
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
}
