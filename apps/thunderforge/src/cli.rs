//! The server's command line.

use clap::Parser;

#[derive(Parser, Debug)]
#[command(name = "thunderforge")]
#[command(about = "A virtual tabletop for the modern era.")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<crate::migrate::Command>,
    #[arg(
        short,
        long,
        default_value = "127.0.0.1",
        help = "IP address to bind the server to"
    )]
    pub ip_address: String,
    #[arg(
        short,
        long,
        default_value_t = 30000,
        help = "Port to bind the server to"
    )]
    pub port: u16,
    #[arg(short, long, help = "Where do you want ThunderForgeVTT to store data?")]
    pub data_path: Option<String>,
    #[arg(
        long,
        env = "STATIC_DIR",
        help = "Where the built web client is served from (default: <data-path>/client)"
    )]
    pub static_dir: Option<String>,
    #[arg(
        long,
        env = "DEMO_DIR",
        help = "Where the built demo is served from, at /demo (default: no demo)"
    )]
    pub demo_dir: Option<String>,
    #[arg(
        long,
        env = "THUNDERFORGE_BASE_MAPS_DIR",
        help = "Where the base maps a new world can open on are (`make base-maps`; default: none)"
    )]
    pub base_maps_dir: Option<String>,
    #[arg(
        long,
        env = "THUNDERFORGE_BASE_MAPS_DEFAULT",
        help = "The base map a new world opens on when none is named, or `none` (default: grassy-path-ambush)"
    )]
    pub base_maps_default: Option<String>,
    #[arg(
        short,
        long,
        default_value = "redis://127.0.0.1/",
        help = "What redis url would you like to connect to?"
    )]
    pub redis_url: String,
}
