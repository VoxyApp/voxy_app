// use axum::{Router, middleware};
// use service_media::lib_rtc::sfu::MediaRouterConfig;
// use service_media::lib_rtc::sfu::PacketRouterConfig;
// use service_media::lib_rtc::sfu::SfuCommand;
// use service_media::lib_rtc::sfu::SfuConfig;
// use service_media::{
//     Result, consts::RECREATE, init_clients, lib_rtc::sfu::SfuMediaServer,
//     lib_rtc::signaling::server::SignalingServer, service_config,
// };
// use std::env;
// use std::net::SocketAddr;
// use std::sync::Arc;
// use tokio::net::TcpListener;
// use tracing::{error, info};

// #[tokio::main]
// async fn main() -> Result<()> {
//     tracing_subscriber::fmt()
//         // .without_time()
//         .with_target(false)
//         .with_max_level(
//             #[cfg(debug_assertions)]
//             tracing::Level::DEBUG,
//             #[cfg(not(debug_assertions))]
//             tracing::Level::INFO,
//         )
//         .init();

//     let con_params = ConnectionParams {
//         use_keyspace: Some("media".into()),
//         migrate: false,
//         ..Default::default()
//     };
//     let scylla = Arc::new(ScyllaClient::connect(&con_params).await?);
//     let redis = Arc::new(RedisClient::default().await?);

//     let mm = ModelManager::new().with_redis(redis).with_scylla(scylla);
//     let mm = Arc::new(mm);

//     // -- Init allowed OAuth2 clients
//     init_clients(&mm.clone(), Some(&[service_config().CLIENT_ID.as_str()])).await?;

//     // -- Configure CORS
//     let cors = CorsLayer::permissive();

//     // -- Create SFU Media Server
//     let socket_address = service_media::lib_rtc::utils::select_host_address();
//     let sfu_config = SfuConfig {
//         media_router_config: MediaRouterConfig {
//             id: "media-router-0".to_string(),
//         },
//         packet_router_config: PacketRouterConfig {
//             id: "pkt-router-0".to_string(),
//             socket_address: SocketAddr::new(socket_address, 0),
//         },
//     };

//     let Ok((sfu_command_tx, mut sfu_message_rx)) = SfuMediaServer::spawn(sfu_config).await else {
//         panic!("Failed to spawn SFU Media Server");
//     };

//     // -- Create Signaling Server with SFU integration
//     let signaling_server = SignalingServer::with_sfu(sfu_command_tx.clone());

//     // -- Start SFU message relay TODO: Сделать spawn как в SFU
//     let signaling_server_clone = signaling_server.clone();
//     let message_relay_handle = tokio::spawn(async move {
//         while let Some(message) = sfu_message_rx.recv().await {
//             if let Err(e) = signaling_server_clone
//                 .send_message(&message.to.clone(), Arc::new(message))
//                 .await
//             {
//                 error!("Failed to relay SFU message: {}", e);
//             }
//         }
//     });

//     // -- Define Routes
//     let routes_all = Router::new()
//         .merge(signaling_server.into_router())
//         .layer(middleware::map_response(mw_response_map))
//         .layer(middleware::from_fn_with_state(mm.clone(), mw_ctx_resolver))
//         .layer(CookieManagerLayer::new())
//         .layer(middleware::from_fn(mw_req_stamp_resolver))
//         .layer(cors)
//         .layer(CompressionLayer::new())
//         .fallback_service(routes_static::serve_dir(&web_config().WEB_FOLDER));

//     // region:    --- Start Server

//     let media_server_address =
//         env::var("MEDIA_SERVER_ADDRESS").unwrap_or(String::from("127.0.0.1:8002"));
//     let listener = TcpListener::bind(&media_server_address).await.unwrap();

//     info!("{:<12} - {:?}\n", "LISTENING", listener.local_addr()?);
//     info!("🎵 SFU Media Server integrated and ready");
//     info!(
//         "📡 WebSocket signaling available at ws://{}/ws",
//         media_server_address
//     );

//     axum::serve(listener, routes_all.into_make_service())
//         .await
//         .unwrap();

//     // endregion: --- Start Server

//     _ = sfu_command_tx.send(SfuCommand::Shutdown);
//     message_relay_handle.abort();

//     Ok(())
// }

fn main() {}
