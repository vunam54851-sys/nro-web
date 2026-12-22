use super::*;

async fn request(app: &Router, method: Method, path: &str, validators: &[&str]) -> Response {
    let mut request = Request::builder().method(method).uri(path);
    for value in validators {
        request = request.header(header::IF_NONE_MATCH, *value);
    }
    app.clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn static_assets_revalidate_get_and_head_with_weak_etags() {
    let (state, _) = setup().await;
    let app = router(state);
    for (path, mime) in [
        ("/", "text/html"),
        ("/app.mjs", "text/javascript"),
        ("/model.mjs", "text/javascript"),
        ("/styles.css", "text/css"),
        ("/schema.json", "application/json"),
    ] {
        let first = request(&app, Method::GET, path, &[]).await;
        assert_eq!(first.status(), StatusCode::OK, "{path}");
        assert_eq!(first.headers()[header::CACHE_CONTROL], "no-cache");
        assert!(first.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with(mime));
        let etag = first.headers()[header::ETAG].to_str().unwrap().to_owned();
        let strong_tag = etag.strip_prefix("W/").unwrap();
        assert!(!first
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .is_empty());

        let list = format!("\"other,opaque\", {strong_tag}");
        for (method, values) in [
            (Method::GET, vec![etag.as_str()]),
            (Method::GET, vec!["\"stale\"", list.as_str()]),
            (Method::HEAD, vec![strong_tag]),
            (Method::GET, vec!["*"]),
        ] {
            let response = request(&app, method, path, &values).await;
            assert_eq!(response.status(), StatusCode::NOT_MODIFIED, "{path}");
            assert_eq!(response.headers()[header::ETAG], etag.as_str());
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
            assert_eq!(
                response
                    .headers()
                    .get_all(header::VARY)
                    .iter()
                    .collect::<Vec<_>>(),
                ["Accept-Encoding", "Origin"]
            );
            assert!(response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .is_empty());
        }

        let miss = request(&app, Method::GET, path, &["W/\"stale\""]).await;
        assert_eq!(miss.status(), StatusCode::OK, "{path}");
        assert_eq!(miss.headers()[header::ETAG], etag.as_str());
    }
}

#[tokio::test]
async fn config_and_api_responses_never_revalidate() {
    let (state, _) = setup().await;
    let app = router(state);
    for (path, status) in [
        ("/config.js", StatusCode::OK),
        ("/api/session", StatusCode::UNAUTHORIZED),
    ] {
        let response = request(&app, Method::GET, path, &["*"]).await;
        assert_eq!(response.status(), status, "{path}");
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert!(!response.headers().contains_key(header::ETAG));
    }
}
