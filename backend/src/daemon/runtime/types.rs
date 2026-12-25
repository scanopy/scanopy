use std::sync::Arc;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::daemon::{
    shared::{config::ConfigStore, services::DaemonServiceFactory},
    utils::base::PlatformDaemonUtils,
};
use crate::installer::report::{InstallOutcome, InstallReportRequest};

#[derive(Serialize, Deserialize)]
pub struct InitializeDaemonRequest {
    pub site_id: Uuid,
    pub api_key: String,
}

pub struct DaemonAppState {
    pub config: Arc<ConfigStore>,
    pub services: Arc<DaemonServiceFactory>,
    pub utils: PlatformDaemonUtils,
    /// An install started this process and waits for the server to reach it. Read once at startup:
    /// a report that appears later is for the process that replaces this one.
    pub started_by_waiting_install: bool,
}

impl DaemonAppState {
    pub async fn new(
        config: Arc<ConfigStore>,
        utils: PlatformDaemonUtils,
        scan_runtime: tokio::runtime::Handle,
    ) -> anyhow::Result<Arc<Self>> {
        config.initialize().await?;

        let services = Arc::new(DaemonServiceFactory::new(config.clone(), scan_runtime).await?);
        let started_by_waiting_install = InstallReportRequest::read_left_in(config.dir())
            .is_some_and(|report| report.outcome == InstallOutcome::Running);
        Ok(Arc::new(Self {
            config,
            services,
            utils,
            started_by_waiting_install,
        }))
    }
}
