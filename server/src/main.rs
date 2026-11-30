use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tekconnect_server::clock::{Clock, SystemClock};
use tekconnect_server::config::Config;
use tekconnect_server::db::{self, Db};
use tekconnect_server::log::{Logger, StderrSink};
use tekconnect_server::{purge, router, AppState};

#[tokio::main]
async fn main() {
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
