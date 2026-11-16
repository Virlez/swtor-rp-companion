use anyhow::{ensure, Result};
use nexus_rp::{
    api::{router, AppState},
    store::Store,
};
use std::{env, sync::Arc};

#[tokio::main]
async fn main() -> Result<()> {
    let demo = env::args().any(|a| a == "--demo");
    let bind = env::var("NEXUS_BIND").unwrap_or("127.0.0.1:8765".into());
    let addr: std::net::SocketAddr = bind.parse()?;
    ensure!(
        !demo || addr.ip().is_loopback(),
        "Le mode démo doit rester sur localhost"
    );
    let store = Store::new(
        env::var("NEXUS_DB").unwrap_or(
            if demo {
                "data/demo.sqlite"
            } else {
                "data/community.sqlite"
            }
            .into(),
        ),
    )?;
    if demo {
        store.demo()?;
    }
    let state = Arc::new(AppState {
        store,
        demo,
        discord_key: env::var("DISCORD_PUBLIC_KEY").ok(),
        guild_id: env::var("DISCORD_GUILD_ID").unwrap_or_default(),
        mod_roles: env::var("DISCORD_MOD_ROLE_IDS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect(),
    });
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!(
        "Nexus RP : http://{addr}{}",
        if demo { " · DÉMO LOCALE" } else { "" }
    );
    axum::serve(listener, router(state)).await?;
    Ok(())
}
