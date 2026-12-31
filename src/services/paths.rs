//! Directorios estándar de la aplicación en Windows.

use std::path::PathBuf;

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
    /// Resuelve las rutas estándar (`%APPDATA%\AnimePlayer`,
    /// `%LOCALAPPDATA%\AnimePlayer\cache`). `ANIMEPLAYER_DATA_DIR` permite aislar
    /// perfiles (pruebas y desarrollo) sin tocar los datos del usuario.
    pub fn resolve() -> Self {
        let base = directories::BaseDirs::new();
        let (data_dir, cache_dir) = if let Ok(custom) = std::env::var("ANIMEPLAYER_DATA_DIR") {
            let root = PathBuf::from(custom);
            (root.join("data"), root.join("cache"))
        } else if let Some(base) = &base {
            (
                base.data_dir().join("AnimePlayer"),
                base.cache_dir().join("AnimePlayer").join("cache"),
            )
        } else {
            (
                std::env::temp_dir().join("AnimePlayer").join("data"),
                std::env::temp_dir().join("AnimePlayer").join("cache"),
            )
        };
        Self::from_roots(data_dir, cache_dir)
    }

    pub fn from_roots(data_dir: PathBuf, cache_dir: PathBuf) -> Self {
        Self {
            images_dir: cache_dir.join("images"),
            logs_dir: data_dir.join("logs"),
            db_path: data_dir.join("animeplayer.db"),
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
        if let Ok(read) = std::fs::read_dir(&self.images_dir) {
            for entry in read.flatten() {
                if entry.path().is_file() && std::fs::remove_file(entry.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rutas_derivadas_coherentes() {
        let p = AppPaths::from_roots(PathBuf::from("d"), PathBuf::from("c"));
        assert_eq!(p.db_path, PathBuf::from("d").join("animeplayer.db"));
        assert_eq!(p.images_dir, PathBuf::from("c").join("images"));
        assert_eq!(p.logs_dir, PathBuf::from("d").join("logs"));
    }
}
