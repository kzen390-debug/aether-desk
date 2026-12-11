use app_core::{app_data_root, AppError, AppEvent, AppResult, EventBus, UpdateInfo};
use futures_util::StreamExt;
use semver::Version;
use serde::Deserialize;
use std::path::PathBuf;
use std::process::Command;
use tokio::io::AsyncWriteExt;

const GITHUB_REPO: &str = "kzen390-debug/aether-desk";

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

pub struct UpdateManager {
    http: reqwest::Client,
    events: EventBus,
    current_version: String,
}

impl UpdateManager {
    pub fn new(events: EventBus, current_version: String) -> Self {
        Self {
            http: reqwest::Client::builder()
                .user_agent("AetherDesk-Updater/1.0")
                .timeout(std::time::Duration::from_secs(300))
                .build()
                .unwrap_or_default(),
            events,
            current_version,
        }
    }

    pub async fn check_for_updates(&self) -> AppResult<UpdateInfo> {
        let url = format!("https://api.github.com/repos/{}/releases/latest", GITHUB_REPO);
        let resp = self
            .http
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| AppError::Updater(format!("Failed to check GitHub Releases: {}", e)))?;

        if resp.status().as_u16() == 404 {
            return Ok(UpdateInfo {
                current_version: self.current_version.clone(),
                latest_version: self.current_version.clone(),
                update_available: false,
                release_name: format!("v{}", self.current_version),
                release_notes: "You are running the latest version of Aether Desk.".into(),
                html_url: format!("https://github.com/{}/releases", GITHUB_REPO),
                download_url: None,
                asset_name: None,
                published_at: None,
            });
        }

        if !resp.status().is_success() {
            return Err(AppError::Updater(format!(
                "GitHub Releases returned HTTP {}",
                resp.status()
            )));
        }

        let release: GithubRelease = resp
            .json()
            .await
            .map_err(|e| AppError::Updater(format!("Invalid release payload: {}", e)))?;

        let latest_clean = release.tag_name.trim_start_matches('v').to_string();
        let update_available = match (
            Version::parse(&self.current_version),
            Version::parse(&latest_clean),
        ) {
            (Ok(cur), Ok(lat)) => lat > cur,
            _ => latest_clean != self.current_version,
        };

        let matched_asset = select_platform_asset(&release.assets);

        Ok(UpdateInfo {
            current_version: self.current_version.clone(),
            latest_version: latest_clean,
            update_available,
            release_name: release.name.unwrap_or(release.tag_name),
            release_notes: release.body.unwrap_or_else(|| "Bug fixes and improvements.".into()),
            html_url: release.html_url,
            download_url: matched_asset.as_ref().map(|a| a.browser_download_url.clone()),
            asset_name: matched_asset.as_ref().map(|a| a.name.clone()),
            published_at: release.published_at,
        })
    }

    pub async fn download_and_install(&self, download_url: &str, asset_name: &str) -> AppResult<String> {
        let updates_dir = app_data_root().join("updates");
        std::fs::create_dir_all(&updates_dir)?;
        let target_path: PathBuf = updates_dir.join(asset_name);

        self.events.publish(AppEvent::UpdateProgress {
            downloaded_bytes: 0,
            total_bytes: 0,
            percent: 0.0,
            stage: "downloading".into(),
        });

        let resp = self
            .http
            .get(download_url)
            .send()
            .await
            .map_err(|e| AppError::Updater(format!("Download failed: {}", e)))?;

        if !resp.status().is_success() {
            return Err(AppError::Updater(format!(
                "Download returned HTTP {}",
                resp.status()
            )));
        }

        let total = resp.content_length().unwrap_or(0);
        let mut file = tokio::fs::File::create(&target_path).await?;
        let mut downloaded: u64 = 0;
        let mut stream = resp.bytes_stream();

        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| AppError::Updater(format!("Stream error: {}", e)))?;
            file.write_all(&bytes).await?;
            downloaded += bytes.len() as u64;
            let percent = if total > 0 {
                (downloaded as f32 / total as f32) * 100.0
            } else {
                0.0
            };
            self.events.publish(AppEvent::UpdateProgress {
                downloaded_bytes: downloaded,
                total_bytes: total,
                percent,
                stage: "downloading".into(),
            });
        }
        file.flush().await?;

        self.events.publish(AppEvent::UpdateProgress {
            downloaded_bytes: downloaded,
            total_bytes: total,
            percent: 100.0,
            stage: "launching_installer".into(),
        });

        #[cfg(target_os = "windows")]
        {
            Command::new("cmd")
                .args(["/C", "start", "", &target_path.to_string_lossy()])
                .spawn()
                .map_err(|e| AppError::Updater(format!("Failed to launch installer: {}", e)))?;
        }

        #[cfg(target_os = "macos")]
        {
            Command::new("open")
                .arg(&target_path)
                .spawn()
                .map_err(|e| AppError::Updater(format!("Failed to open update image: {}", e)))?;
        }

        #[cfg(target_os = "linux")]
        {
            if asset_name.ends_with(".AppImage") {
                let _ = Command::new("chmod").args(["+x", &target_path.to_string_lossy()]).status();
                let _ = Command::new(&target_path).spawn();
            } else {
                let _ = Command::new("xdg-open").arg(&target_path).spawn();
            }
        }

        Ok(target_path.to_string_lossy().to_string())
    }
}

fn select_platform_asset(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    #[cfg(target_os = "windows")]
    {
        assets
            .iter()
            .find(|a| a.name.ends_with("-setup.exe") || a.name.ends_with(".exe"))
            .or_else(|| assets.iter().find(|a| a.name.ends_with(".msi")))
    }

    #[cfg(target_os = "macos")]
    {
        assets.iter().find(|a| a.name.ends_with(".dmg"))
    }

    #[cfg(target_os = "linux")]
    {
        assets
            .iter()
            .find(|a| a.name.ends_with(".AppImage"))
            .or_else(|| assets.iter().find(|a| a.name.ends_with(".deb")))
    }
}
