//! Interface en ligne de commande (mode headless) pour Vellum.

use std::path::PathBuf;

use vellum_cli::dispatch_sync_command;
use vellum_core::{init_services_headless, OpdsServer};
use vellum_domain::AppConfig;

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_help();
        return;
    }

    let mut cfg = AppConfig::from_env();
    if let Some(data_dir) = arg_value(&args, "--data-dir") {
        let data_path = PathBuf::from(data_dir);
        let lib_path = arg_value(&args, "--library-dir")
            .map_or_else(|| data_path.join("library"), PathBuf::from);
        let prev_db_url = cfg.database_url.clone();
        cfg = AppConfig::with_dirs(data_path, lib_path);
        cfg.database_url = prev_db_url;
    } else if let Some(lib_dir) = arg_value(&args, "--library-dir") {
        cfg.library_path = PathBuf::from(lib_dir);
    }

    let services = init_services_headless(cfg);
    let bs = services.book_service.clone();

    if args[0] == "serve" {
        let host = arg_value(&args, "--host")
            .unwrap_or_else(|| vellum_core::opds_server::DEFAULT_BIND_HOST.to_string());
        let port = arg_value(&args, "--port")
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or(services.opds_port);
        let token = Some(services.opds_token.clone());
        println!("Serveur OPDS / Web Companion démarré sur http://{host}:{port}");
        println!(
            "Accès : http://{host}:{port}/?token={}",
            services.opds_token
        );
        if let Err(e) = OpdsServer::run_server_with_services_on(
            (*bs).clone(),
            Some(services.sync_service.clone()),
            &host,
            port,
            token,
        )
        .await
        {
            exit_err(&format!("Erreur serveur : {e}"));
        }
        return;
    }

    match dispatch_sync_command(&args, &bs) {
        Ok(out) => println!("{out}"),
        Err(err) => {
            if err.starts_with("Commande inconnue") {
                eprintln!("{err}");
                print_help();
                std::process::exit(1);
            }
            exit_err(&err);
        }
    }
}

fn exit_err(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(1);
}

fn print_help() {
    println!(
        "vellum-cli — Gestion headless de bibliothèque Vellum\n\
         \n\
         COMMANDES :\n\
           list [--search <q>] [--tag <t>]         Lister les livres\n\
           import <fichier>                        Importer un ebook\n\
           polish <book_id>                        Polir un EPUB (métadonnées, couverture, TOC)\n\
           convert <fmt> <--all | id...>           Convertir un lot de livres (epub, kepub, pdf, cbz, txt)\n\
           audit                                   Auditer la santé de la bibliothèque\n\
           detect-languages [--missing-only]       Détecter et corriger la langue des livres\n\
           export <csv|json|bibtex> <sortie>       Exporter le catalogue\n\
           watch <dossier> [--keep]                Scanner un dossier Watch Folder\n\
           index <book_id>                         Indexer le texte d'un livre (FTS5)\n\
           search-content <requête>                Rechercher dans le texte des livres\n\
           serve [--port <p>]                      Démarrer le serveur OPDS / Web Companion"
    );
}
