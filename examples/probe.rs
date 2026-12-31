//! Sonda manual de desarrollo: comprueba proveedores reales desde la línea de comandos.
//! Uso: cargo run --example probe -- [detail|home|sources|resolve|search]

use animeplayer::providers::{CatalogQuery, ProviderHub};
use animeplayer::services::home::load_home;
use animeplayer::services::network::HttpClient;

#[tokio::main]
async fn main() {
    let hub = ProviderHub::new(HttpClient::new());
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("home");
    match cmd {
        "detail" => {
            let slug = args.get(2).map(String::as_str).unwrap_or("one-piece");
            match hub.episodes.detail(slug).await {
                Ok(d) => println!(
                    "OK {} eps={} mal={:?} year={:?}",
                    d.title,
                    d.episodes.len(),
                    d.mal_id,
                    d.year
                ),
                Err(e) => println!("ERR {e:?}"),
            }
        }
        "home" => match load_home(&hub).await {
            Ok(h) => {
                println!(
                    "hero={:?} latest={} rows={:?}",
                    h.hero.as_ref().map(|b| b.detail.title.clone()),
                    h.latest.len(),
                    h.rows
                        .iter()
                        .map(|r| (r.kind, r.items.len()))
                        .collect::<Vec<_>>()
                );
                for i in &h.issues {
                    println!("ISSUE: {i}");
                }
                if let Some(hero) = &h.hero {
                    println!(
                        "hero banner={:?} meta={}",
                        hero.banner_url(),
                        hero.meta.is_some()
                    );
                }
            }
            Err(e) => println!("ERR {e}"),
        },
        "sources" => {
            let slug = args.get(2).map(String::as_str).unwrap_or("naruto");
            let ep: i32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1);
            match hub.episodes.episode_sources(slug, ep).await {
                Ok(s) => {
                    println!("{} embeds:", s.embeds.len());
                    for e in &s.embeds {
                        println!("  {} {} {}", e.name, e.audio, e.url);
                    }
                    for e in s.ordered_embeds(false).iter().take(4) {
                        match hub.streams.resolve(e).await {
                            Ok(r) => {
                                println!("RESOLVED {} -> {} (ref={:?})", e.name, r.url, r.referer)
                            }
                            Err(err) => println!("FAIL {} -> {err}", e.name),
                        }
                    }
                }
                Err(e) => println!("ERR {e}"),
            }
        }
        "search" => {
            let q = args.get(2).map(String::as_str).unwrap_or("attack on titan");
            match hub
                .catalog
                .catalog_page(&CatalogQuery {
                    search: q.into(),
                    page: 1,
                    ..Default::default()
                })
                .await
            {
                Ok(p) => println!(
                    "total={} items={:?}",
                    p.total_results,
                    p.media.iter().map(|m| m.title.clone()).collect::<Vec<_>>()
                ),
                Err(e) => println!("ERR {e:?}"),
            }
        }
        _ => println!("comando desconocido"),
    }
}
