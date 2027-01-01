use anyhow::{ensure, Result};
use nexus_rp::{
    api::router,
    community::{config, AppState, Community, Guild},
    store::Store,
};
use std::{env, net::SocketAddr, path::PathBuf, sync::Arc};

fn address(bind: Option<String>, port: Option<String>) -> Result<SocketAddr> {
    if let Some(bind) = bind {
        return Ok(bind.parse()?);
    }
    if let Some(port) = port {
        let port = port.parse::<u16>()?;
        ensure!(port > 0, "PORT invalide");
        return Ok(([0, 0, 0, 0], port).into());
    }
    Ok(([127, 0, 0, 1], 8765).into())
}
#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.iter().any(|a| a == "--invalidate-restored-auth") {
        ensure!(
            args.len() == 3 && args[0] == "--invalidate-restored-auth",
            "Usage : nexus-server --invalidate-restored-auth BASE.sqlite GUILDE"
        );
        Store::invalidate_restored_auth(
            std::path::Path::new(&args[1]),
            args[2].to_str().unwrap_or_default(),
        )?;
        println!("Codes, sessions et reprises OAuth invalidés. Serveur arrêté.");
        return Ok(());
    }
    let var = |name| env::var(name).ok();
    let demo = env::args().any(|a| a == "--demo");
    let addr = address(var("NEXUS_BIND"), var("PORT"))?;
    let dir = PathBuf::from(var("NEXUS_DATA").unwrap_or("data".into()));
    let mut state = if demo {
        ensure!(
            addr.ip().is_loopback() && var("PORT").is_none(),
            "Démo locale uniquement"
        );
        let store = Store::community(&dir.join("demo-server.sqlite"), "demo", false)?;
        store.demo()?;
        let guild = Guild {
            id: "demo".into(),
            name: "Démo".into(),
            roles: vec![],
        };
        AppState {
            communities: [("demo".into(), Community::new(guild, store))].into(),
            demo: true,
            discord_key: None,
            rooms: None,
            oauth: None,
        }
    } else {
        let guilds = config(
            var("NEXUS_GUILDS"),
            var("DISCORD_GUILD_ID"),
            var("DISCORD_MOD_ROLE_IDS"),
        )?;
        let legacy = var("NEXUS_DB")
            .map(PathBuf::from)
            .unwrap_or_else(|| dir.join("community.sqlite"));
        ensure!(
            var("NEXUS_DB").is_none() || legacy.try_exists()?,
            "NEXUS_DB introuvable, vérifier le chemin et le volume de reprise"
        );
        AppState::open(
            &dir,
            guilds,
            env::var("DISCORD_PUBLIC_KEY")?,
            &legacy,
            var("NEXUS_LEGACY_GUILD_ID"),
        )?
    };
    if !demo {
        match nexus_rp::oauth::OAuthService::from_env() {
            Ok(oauth) => state.oauth = oauth,
            Err(_) => eprintln!(
                "OAuth Discord désactivé : vérifier les quatre variables ; /lier reste disponible"
            ),
        }
    }
    if let Some(rooms) = state.rooms.clone() {
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(600));
            loop {
                tick.tick().await;
                let rooms = rooms.clone();
                // Do not log guest names, invite codes, tokens or room histories.
                let _ = tokio::task::spawn_blocking(move || rooms.purge()).await;
            }
        });
    }
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("Nexus RP : http://{addr}");
    axum::serve(listener, router(Arc::new(state))).await?;
    Ok(())
}
#[test]
fn railway_port() {
    assert!(address(None, None).unwrap().ip().is_loopback());
    assert_eq!(
        address(None, Some("4321".into())).unwrap().to_string(),
        "0.0.0.0:4321"
    );
    assert_eq!(
        address(Some("127.0.0.1:42".into()), Some("4321".into()))
            .unwrap()
            .port(),
        42
    );
}
