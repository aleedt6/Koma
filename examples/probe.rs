//! Sonda manual de desarrollo: comprueba proveedores reales desde la línea de comandos.
//! Uso: cargo run --example probe -- [detail|home|sources|resolve|search]

use koma::providers::{CatalogQuery, ProviderHub};
use koma::services::home::load_home;
use koma::services::network::HttpClient;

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
        "home" => match load_home(
            &hub,
            &koma::database::Database::open_in_memory().expect("db"),
        )
        .await
        {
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
        "multi" => {
            let db = koma::database::Database::open_in_memory().expect("db");
            let q = args.get(2).map(String::as_str).unwrap_or("frieren");
            println!("--- search_unified({q})");
            match koma::services::search::search_unified(&hub, &db, q).await {
                Ok(out) => {
                    println!(
                        "total={} items={}",
                        out.page.total_results,
                        out.page.media.len()
                    );
                    for m in out.page.media.iter().take(20) {
                        println!("  {} | {} | {}", m.slug, m.title, m.kind);
                    }
                }
                Err(e) => println!("ERR {e}"),
            }
            let slug = args
                .get(3)
                .map(String::as_str)
                .unwrap_or("tioanime:sousou-no-frieren");
            println!("--- provider_detail({slug})");
            match koma::services::aggregator::provider_detail(&hub, &db, slug).await {
                Ok(b) => {
                    println!(
                        "id={} title={} year={:?} eps={} mal={:?} meta={} banner={}",
                        b.detail.id,
                        b.detail.title,
                        b.detail.year,
                        b.detail.episodes.len(),
                        b.detail.mal_id,
                        b.meta.is_some(),
                        b.meta.as_ref().and_then(|m| m.banner.as_ref()).is_some()
                    );
                    for row in koma::services::aggregator::stored_provider_entries(&db, slug) {
                        println!(
                            "  entry {}:{} eps={} year={:?}",
                            row.provider, row.provider_id, row.episode_count, row.year
                        );
                    }
                }
                Err(e) => println!("ERR {e}"),
            }
            println!("--- episode_embeds({slug}, ep 1)");
            let embeds =
                koma::services::aggregator::episode_embeds(&hub.stremio, &db, slug, 1).await;
            println!("embeds={}", embeds.len());
            for e in &embeds {
                println!(
                    "  {} | audio={} lang={} direct={} ref={:?} url={}",
                    e.name, e.audio, e.language, e.direct, e.referer, e.url
                );
            }
            if let Some(first) = embeds.first() {
                match hub.streams.resolve(first).await {
                    Ok(r) => println!(
                        "  resolve OK server={} hls={} ua={} url={}",
                        r.server,
                        r.is_hls,
                        r.user_agent.is_some(),
                        r.url
                    ),
                    Err(e) => println!("  resolve ERR {e}"),
                }
            }
        }
        "homecount" => {
            let db = koma::database::Database::open_in_memory().expect("db");
            match load_home(&hub, &db).await {
                Ok(h) => {
                    println!(
                        "hero={:?} latest={} rows={}",
                        h.hero.as_ref().map(|b| b.detail.title.clone()),
                        h.latest.len(),
                        h.rows.len()
                    );
                    for row in &h.rows {
                        let ext = row.items.iter().filter(|i| i.slug.contains(':')).count();
                        println!(
                            "row {:?} total={} externos={} muestra={:?}",
                            row.kind,
                            row.items.len(),
                            ext,
                            row.items
                                .iter()
                                .filter(|i| i.slug.contains(':'))
                                .map(|i| i.slug.clone())
                                .collect::<Vec<_>>()
                        );
                    }
                }
                Err(e) => println!("ERR {e}"),
            }
        }
        "fribb" => {
            let db = koma::database::Database::open_in_memory().expect("db");
            let t = std::time::Instant::now();
            match koma::services::identity::sync_identity_cache(&HttpClient::new(), &db).await {
                Ok(n) => println!(
                    "fribb ok: {n} entradas en {:.2}s (tabla={})",
                    t.elapsed().as_secs_f64(),
                    db.anime_id_map_count()
                ),
                Err(e) => println!("fribb ERR: {e}"),
            }
        }
        _ => println!("comando desconocido (detail|home|sources|search|multi|fribb)"),
    }
}
