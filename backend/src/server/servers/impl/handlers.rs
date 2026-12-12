use crate::server::{
    config::AppState,
    servers::{r#impl::base::Server, service::ServerService},
    shared::handlers::{query::NoFilterQuery, traits::CrudHandlers},
};

impl CrudHandlers for Server {
    type Service = ServerService;
    type FilterQuery = NoFilterQuery;
    type OrderField = crate::server::shared::handlers::ordering::NoOrderField;

    fn get_service(state: &AppState) -> &Self::Service {
        &state.services.server_service
    }
}
