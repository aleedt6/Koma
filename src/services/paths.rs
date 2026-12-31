//! Directorios estándar de Koma en Windows (`%APPDATA%\Koma`, `%LOCALAPPDATA%\Koma\cache`).
//!
//! Si existe una instalación anterior con el nombre histórico `AnimePlayer`, la primera vez
//! se migran sus datos y su caché moviendo los directorios y la base de datos a los nombres
//! nuevos; si el movimiento no fuera posible, se sigue usando la carpeta antigua para no
//! perder el progreso. `KOMA_DATA_DIR` (o el histórico `ANIMEPLAYER_DATA_DIR`) permite aislar
//! perfiles de prueba.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    /// Datos del usuario: base de datos, ajustes, registros.
    pub data_dir: PathBuf,
    /// Caché reconstruible: imágenes y respuestas.
    pub cache_dir: PathBuf,
    pub images_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub db_path: PathBuf,
}

impl AppPaths {
    /// Resuelve las rutas estándar (`%APPDATA%\Koma`, `%LOCALAPPDATA%\Koma\cache`).
    pub fn resolve() -> Self {
        let base = directories::BaseDirs::new();
        let (data_dir, cache_dir) =
            if let Some(custom) = env_dir(&["KOMA_DATA_DIR", "ANIMEPLAYER_DATA_DIR"]) {
                let root = PathBuf::from(custom);
                (root.join("data"), root.join("cache"))
            } else if let Some(base) = &base {
                let data = migrate_dir(
                    &base.data_dir().join("AnimePlayer"),
                    &base.data_dir().join("Koma"),
                );
                let cache = migrate_dir(
                    &base.cache_dir().join("AnimePlayer").join("cache"),
                    &base.cache_dir().join("Koma").join("cache"),
                );
                (data, cache)
            } else {
                (
                    std::env::temp_dir().join("Koma").join("data"),
                    std::env::temp_dir().join("Koma").join("cache"),
                )
            };
        Self::from_roots(data_dir, cache_dir)
    }

    pub fn from_roots(data_dir: PathBuf, cache_dir: PathBuf) -> Self {
        let db_path = migrate_db_file(&data_dir);
        Self {
            images_dir: cache_dir.join("images"),
            logs_dir: data_dir.join("logs"),
            db_path,
            data_dir,
            cache_dir,
        }
    }

    pub fn ensure(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.cache_dir)?;
        std::fs::create_dir_all(&self.images_dir)?;
        std::fs::create_dir_all(&self.logs_dir)?;
        Ok(())
    }

    /// Borra la caché de imágenes en disco. Devuelve cuántos archivos eliminó.
    pub fn clear_image_cache(&self) -> usize {
        let mut removed = 0;
        if let Ok(entries) = std::fs::read_dir(&self.images_dir) {
            for entry in entries.flatten() {
                if entry.path().is_file() && std::fs::remove_file(entry.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        removed
    }
}

/// Primer valor no vacío de las variables de entorno indicadas.
fn env_dir(names: &[&str]) -> Option<String> {
    for name in names {
        if let Ok(v) = std::env::var(name) {
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

/// Devuelve `new` si existe; si no y `legacy` existe, intenta moverlo a `new`. Si el movimiento
/// falla (p. ej. archivos abiertos por otra instancia), conserva `legacy` para no perder datos.
fn migrate_dir(legacy: &Path, new: &Path) -> PathBuf {
    if new.exists() {
        return new.to_path_buf();
    }
    if legacy.exists() {
        // En Windows el directorio padre del destino debe existir para poder mover la carpeta
        // (p. ej. `%LOCALAPPDATA%\Koma` antes de mover `…\AnimePlayer\cache`).
        if let Some(parent) = new.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::rename(legacy, new).is_ok() {
            return new.to_path_buf();
        }
        return legacy.to_path_buf();
    }
    new.to_path_buf()
}

/// Ruta de la base de datos (`koma.db`), migrando `animeplayer.db` (y sus `-wal`/`-shm`) si
/// todavía no existe la nueva.
fn migrate_db_file(data_dir: &Path) -> PathBuf {
    let new_db = data_dir.join("koma.db");
    let legacy_db = data_dir.join("animeplayer.db");
    if !new_db.exists() && legacy_db.exists() {
        let _ = std::fs::rename(&legacy_db, &new_db);
        for suffix in ["-wal", "-shm"] {
            let legacy = data_dir.join(format!("animeplayer.db{suffix}"));
            let new = data_dir.join(format!("koma.db{suffix}"));
            if legacy.exists() && !new.exists() {
                let _ = std::fs::rename(&legacy, &new);
            }
        }
    }
    new_db
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rutas_derivadas_coherentes() {
        let p = AppPaths::from_roots(PathBuf::from("d"), PathBuf::from("c"));
        assert_eq!(p.db_path, PathBuf::from("d").join("koma.db"));
        assert_eq!(p.images_dir, PathBuf::from("c").join("images"));
        assert_eq!(p.logs_dir, PathBuf::from("d").join("logs"));
    }

    #[test]
    fn migra_directorio_y_base_de_datos_heredados() {
        let base = std::env::temp_dir().join(format!("koma-paths-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        // 1) Directorio heredado con la base de datos antigua.
        let legacy = base.join("AnimePlayer");
        let new = base.join("Koma");
        std::fs::create_dir_all(legacy.join("logs")).unwrap();
        std::fs::write(legacy.join("animeplayer.db"), b"db").unwrap();
        std::fs::write(legacy.join("animeplayer.db-wal"), b"wal").unwrap();
        assert_eq!(migrate_dir(&legacy, &new), new);
        assert!(new.join("logs").is_dir());
        assert!(!legacy.exists());

        // 2) La base de datos pasa a llamarse koma.db y conserva el contenido.
        assert_eq!(migrate_db_file(&new), new.join("koma.db"));
        assert!(new.join("koma.db").is_file());
        assert!(new.join("koma.db-wal").is_file());
        assert!(!new.join("animeplayer.db").exists());
        assert_eq!(std::fs::read(new.join("koma.db")).unwrap(), b"db");

        // 3) La carpeta destino puede estar en un padre que aún no existe (caso de la caché:
        //    %LOCALAPPDATA%\Koma\cache antes de que exista %LOCALAPPDATA%\Koma).
        let legacy_cache = base.join("OldCache").join("cache");
        std::fs::create_dir_all(legacy_cache.join("images")).unwrap();
        std::fs::write(legacy_cache.join("images").join("a.img"), b"img").unwrap();
        let new_cache = base.join("NewRoot").join("cache");
        assert_eq!(migrate_dir(&legacy_cache, &new_cache), new_cache);
        assert!(new_cache.join("images").join("a.img").is_file());
        assert!(!legacy_cache.exists());

        // 4) Si ya existe la carpeta nueva, no se toca ni se sobrescribe nada.
        let other_legacy = base.join("Legacy2");
        std::fs::create_dir_all(&other_legacy).unwrap();
        std::fs::write(other_legacy.join("x"), b"old").unwrap();
        assert_eq!(migrate_dir(&other_legacy, &new), new);
        assert!(other_legacy.join("x").is_file());
        // La base nueva nunca se sobrescribe con una heredada.
        std::fs::write(new.join("animeplayer.db"), b"vieja").unwrap();
        assert_eq!(migrate_db_file(&new), new.join("koma.db"));
        assert_eq!(std::fs::read(new.join("koma.db")).unwrap(), b"db");

        let _ = std::fs::remove_dir_all(&base);
    }
}
