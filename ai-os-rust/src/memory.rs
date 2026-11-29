use fastembed::{EmbeddingModel, InitOptions, TextEmbedding};
use rusqlite::{Connection, params};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

pub struct Memory {
    db: Arc<Mutex<Connection>>,
    model: Arc<Mutex<Option<TextEmbedding>>>,
}
impl Memory {
    pub fn open(path: &str) -> Result<Self, String> {
        if let Some(parent) = Path::new(path).parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?
        }
        let c = Connection::open(path).map_err(|e| e.to_string())?;
        let _=c.execute_batch("CREATE TABLE IF NOT EXISTS memory(id INTEGER PRIMARY KEY, text TEXT NOT NULL, embedding BLOB NOT NULL);");
        Ok(Self {
            db: Arc::new(Mutex::new(c)),
            model: Arc::new(Mutex::new(None)),
        })
    }
    fn embed_sync(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        let mut model = self.model.lock().map_err(|e| e.to_string())?;
        if model.is_none() {
            *model = Some(
                TextEmbedding::try_new(
                    InitOptions::new(EmbeddingModel::AllMiniLML6V2)
                        .with_show_download_progress(true),
                )
                .map_err(|e| e.to_string())?,
            )
        }
        model
            .as_mut()
            .unwrap()
            .embed(texts.to_vec(), None)
            .map_err(|e| e.to_string())
    }
    pub async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, String> {
        let this = self.clone_for_blocking();
        tokio::task::spawn_blocking(move || this.embed_sync(&texts))
            .await
            .map_err(|e| e.to_string())?
    }
    fn clone_for_blocking(&self) -> Self {
        Self {
            db: self.db.clone(),
            model: self.model.clone(),
        }
    }
    pub async fn store(&self, text: String) -> Result<(), String> {
        let emb = self.embed(vec![text.clone()]).await?.remove(0);
        let bytes = emb.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
        self.db
            .lock()
            .map_err(|e| e.to_string())?
            .execute(
                "INSERT INTO memory(text,embedding) VALUES(?1,?2)",
                params![text, bytes],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub async fn search(&self, q: String, limit: usize) -> Result<Vec<String>, String> {
        let q = self.embed(vec![q]).await?.remove(0);
        let db = self.db.clone();
        tokio::task::spawn_blocking(move || {
            let c = db.lock().map_err(|e| e.to_string())?;
            let mut st = c
                .prepare("SELECT text,embedding FROM memory")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
                })
                .map_err(|e| e.to_string())?;
            let mut scored = vec![];
            for row in rows {
                let (t, b) = row.map_err(|e| e.to_string())?;
                let v: Vec<f32> = b
                    .chunks_exact(4)
                    .map(|x| f32::from_le_bytes(x.try_into().unwrap()))
                    .collect();
                let dot: f32 = q.iter().zip(&v).map(|(a, b)| a * b).sum();
                scored.push((dot, t));
            }
            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
            Ok(scored.into_iter().take(limit).map(|x| x.1).collect())
        })
        .await
        .map_err(|e| e.to_string())?
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn insert_and_cosine_retrieval() {
        let d = tempfile::tempdir().unwrap();
        let m = Memory::open(d.path().join("m.db").to_str().unwrap()).unwrap();
        m.store("cats are small mammals".into()).await.unwrap();
        m.store("the moon orbits earth".into()).await.unwrap();
        let found = m.search("cats and mammals".into(), 1).await.unwrap();
        assert_eq!(found.len(), 1);
    }
}
