use anyhow::{Context, Result};
fn main() -> Result<()> {
    let app = std::env::var("DISCORD_APPLICATION_ID").context("DISCORD_APPLICATION_ID requis")?;
    let guild = std::env::args()
        .nth(1)
        .context("Identifiant de guilde requis en argument")?;
    anyhow::ensure!(
        nexus_rp::community::snowflake(&guild) && nexus_rp::community::snowflake(&app),
        "Identifiant invalide"
    );
    eprintln!("Remplacement des commandes de {app} dans la guilde {guild}");
    let token = std::env::var("DISCORD_BOT_TOKEN").context("DISCORD_BOT_TOKEN requis")?;
    let response = reqwest::blocking::Client::new()
        .put(format!(
            "https://discord.com/api/v10/applications/{app}/guilds/{guild}/commands"
        ))
        .header("Authorization", format!("Bot {token}"))
        .json(&nexus_rp::discord::commands())
        .send()?;
    let status = response.status();
    anyhow::ensure!(
        status.is_success(),
        "Enregistrement Discord refusé : {status}"
    );
    println!("Commandes enregistrées pour le serveur {guild}.");
    Ok(())
}
