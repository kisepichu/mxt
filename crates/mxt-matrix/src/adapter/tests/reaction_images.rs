//! `FetchReactionImage` (design, "Image reactions"): the server's thumbnail
//! of the key's media, else the file, and nothing answered for a key that
//! is not a valid `mxc://` URI, which asks the server for nothing.

use super::previews::{DOWNLOAD, THUMBNAIL, naming};
use super::*;

impl Adapter {
    /// The answer to `FetchReactionImage` for `url`: its bytes.
    async fn reaction_image(&mut self, url: &str) -> Vec<u8> {
        self.effect(MatrixEffect::FetchReactionImage { url: url.into() });
        match self.core.report().await {
            Msg::ReactionImageFetched {
                url: fetched,
                bytes,
            } => {
                assert_eq!(fetched, url);
                bytes.as_bytes().to_vec()
            }
            other => panic!("not the answer of the reaction's image: {other:?}"),
        }
    }
}

#[tokio::test]
async fn an_image_reaction_s_image_is_the_server_s_thumbnail() {
    let mut adapter = Adapter::start().await;
    adapter.mock_thumbnail(200).await;
    adapter
        .server
        .mock_authed_media_download()
        .ok_image()
        .expect(0)
        .mount()
        .await;

    assert_eq!(
        adapter.reaction_image("mxc://example.org/like").await,
        b"binaryjpegthumbnaildata"
    );
    assert_eq!(naming(&adapter.requests(THUMBNAIL).await, "like"), 1);
}

#[tokio::test]
async fn without_the_server_s_thumbnail_an_image_reaction_s_image_is_the_file() {
    let mut adapter = Adapter::start().await;
    adapter.mock_thumbnail(404).await;
    adapter
        .server
        .mock_authed_media_download()
        .ok_bytes(b"the like".to_vec())
        .expect(1)
        .mount()
        .await;

    assert_eq!(
        adapter.reaction_image("mxc://example.org/like").await,
        b"the like"
    );
    assert_eq!(naming(&adapter.requests(DOWNLOAD).await, "like"), 1);
}

#[tokio::test]
async fn a_key_that_is_no_valid_mxc_uri_asks_for_nothing_and_answers_nothing() {
    let mut adapter = Adapter::start().await;
    adapter.mock_thumbnail(200).await;
    // Without a media ID.
    adapter.effect(MatrixEffect::FetchReactionImage {
        url: "mxc://example.org".into(),
    });

    // The next answer is the valid key's.
    assert_eq!(
        adapter.reaction_image("mxc://example.org/like").await,
        b"binaryjpegthumbnaildata"
    );
    let thumbnails = adapter.requests(THUMBNAIL).await;
    assert_eq!(thumbnails.len(), 1, "{thumbnails:?}");
    assert!(adapter.requests(DOWNLOAD).await.is_empty());
}
