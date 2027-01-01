use super::timeline::{item, local, msg, opened, reacted, remote, reset, status};
use super::*;
use crate::effect::ViewContent;
use crate::rich::{Block, CodeRun, Inline, MentionTarget, RichText, Style};
use crate::settings::{ImagePreview, ImageProtocol};
use crate::timeline::{ItemRef, MediaBytes, MessageContent, ReactionImage, TimelineEntry};

const C: &str = "!c:example.org";

fn ui(effect: UiEffect) -> Effect {
    Effect::Ui(effect)
}
pub(super) fn matrix(effect: MatrixEffect) -> Effect {
    Effect::Matrix(effect)
}
/// Message `n` with `content`.
fn with_content(n: u32, content: MessageContent) -> TimelineEntry {
    let mut entry = msg(n);
    if let TimelineEntry::Item(item) = &mut entry {
        item.content = content;
    }
    entry
}
/// `entry` as a local echo that is still being sent.
fn unsent(mut entry: TimelineEntry, txn: &str) -> TimelineEntry {
    if let TimelineEntry::Item(item) = &mut entry {
        item.id = local(txn);
    }
    entry
}
pub(super) fn image(n: u32) -> TimelineEntry {
    with_content(
        n,
        MessageContent::Image {
            name: "cat.png".into(),
            size: Some(2048),
            dimensions: Some((640, 480)),
        },
    )
}
fn file(n: u32) -> TimelineEntry {
    with_content(
        n,
        MessageContent::File {
            name: "notes.pdf".into(),
            size: Some(1024),
            mime: Some("application/pdf".into()),
        },
    )
}
/// A text message of `blocks`.
pub(super) fn rich(n: u32, blocks: Vec<Block>) -> TimelineEntry {
    let rich = RichText { blocks };
    let body = rich.to_plain();
    with_content(n, MessageContent::Text { body, rich })
}
pub(super) fn text(text: &str) -> Inline {
    Inline::Text {
        text: text.into(),
        style: Style::default(),
    }
}
pub(super) fn link(text: &str, url: &str) -> Inline {
    Inline::Link {
        text: text.into(),
        url: url.into(),
        style: Style::default(),
    }
}
pub(super) fn gx(app: &mut App) -> Vec<Effect> {
    no_timers(keys(app, "gx"))
}
fn download(item: ItemRef) -> Effect {
    matrix(MatrixEffect::Download { room: id(C), item })
}
pub(super) fn open_url(url: &str) -> Effect {
    ui(UiEffect::OpenUrl(url.into()))
}
pub(super) fn link_item(url: &str) -> PickerItem {
    PickerItem {
        label: url.into(),
        badge: None,
        key: PickerKey::Url(url.into()),
    }
}
/// The status, which must be Info.
pub(super) fn info(app: &App) -> Option<&str> {
    assert_eq!(
        app.status().map(|status| status.kind),
        Some(StatusKind::Info)
    );
    status(app)
}
fn image_view(n: u32) -> Effect {
    ui(UiEffect::OpenView(ViewContent::Image {
        item: remote(n),
        name: "cat.png".into(),
        size: Some(2048),
        dimensions: Some((640, 480)),
        reactions: Vec::new(),
        reaction_images: Vec::new(),
    }))
}
fn fetch(n: u32) -> Effect {
    matrix(MatrixEffect::FetchImage {
        room: id(C),
        item: remote(n),
    })
}
fn png() -> MediaBytes {
    MediaBytes::from(b"\x89PNG".to_vec())
}
fn fetched(app: &mut App, n: u32) -> Vec<Effect> {
    app.update(Msg::ImageFetched {
        item: remote(n),
        bytes: png(),
    })
}
fn unavailable(app: &mut App, n: u32, reason: &str) -> Vec<Effect> {
    app.update(Msg::ImageUnavailable {
        item: remote(n),
        reason: reason.into(),
    })
}
/// The keys of two image reactions, as beeper/line and mautrix-slack send
/// them.
const LIKE: &str = "mxc://local.beeper.com/like";
const PARTY: &str = "mxc://example.org/party";
fn fetch_reaction(url: &str) -> Effect {
    matrix(MatrixEffect::FetchReactionImage { url: url.into() })
}
fn reaction_fetched(app: &mut App, url: &str) -> Vec<Effect> {
    app.update(Msg::ReactionImageFetched {
        url: url.into(),
        bytes: png(),
    })
}

#[test]
fn gx_on_an_attachment_downloads_it_and_opens_the_saved_file() {
    let mut app = opened();
    reset(&mut app, vec![image(1), file(2)]);
    assert_eq!(gx(&mut app), vec![download(remote(2))]);
    assert_eq!(info(&app), Some("Downloading notes.pdf"));
    keys(&mut app, "k");
    assert_eq!(gx(&mut app), vec![download(remote(1))]);
    assert_eq!(info(&app), Some("Downloading cat.png"));
    let path = "/downloads/cat (1).png";
    assert_eq!(
        app.update(Msg::Downloaded { path: path.into() }),
        vec![ui(UiEffect::OpenPath(path.into()))]
    );
    assert_eq!(status(&app), Some("Saved /downloads/cat (1).png"));
}

#[test]
fn gx_opens_the_only_link_of_a_message() {
    let mut app = opened();
    let docs = "https://example.org/docs";
    reset(
        &mut app,
        vec![rich(
            1,
            vec![Block::Paragraph(vec![text("see "), link("the docs", docs)])],
        )],
    );
    assert_eq!(gx(&mut app), vec![open_url(docs)]);
    assert!(app.picker().is_none());
    // The timeline shows the link text only.
    assert_eq!(info(&app), Some("Opening https://example.org/docs"));
}

#[test]
fn gx_opens_a_bare_url_in_a_message_without_html() {
    let mut app = opened();
    reset(
        &mut app,
        vec![item(remote(1), "see https://example.org/docs")],
    );
    assert_eq!(gx(&mut app), vec![open_url("https://example.org/docs")]);
}

#[test]
fn gx_leaves_out_the_punctuation_around_bare_urls() {
    let docs = "https://example.org/docs";
    let blog = "http://example.com/blog?page=2";
    let mut app = opened();
    reset(
        &mut app,
        vec![rich(
            1,
            vec![Block::Paragraph(vec![
                text("Read https://example.org/docs, then "),
                link("the blog", blog),
                text(" (http://example.com/blog?page=2). Or \"https://example.org/docs\"!"),
                text(" Not a URL: https://"),
            ])],
        )],
    );
    assert_eq!(gx(&mut app), vec![]);
    // In order, each URL once, whether bare or a link.
    assert_eq!(
        app.picker().unwrap().items,
        [link_item(docs), link_item(blog)]
    );
}

#[test]
fn gx_does_not_open_a_url_in_inline_code() {
    let code = Style {
        code: true,
        ..Style::default()
    };
    let mut app = opened();
    reset(
        &mut app,
        vec![rich(
            1,
            vec![Block::Paragraph(vec![
                text("run "),
                Inline::Text {
                    text: "curl https://example.org/api".into(),
                    style: code,
                },
            ])],
        )],
    );
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(status(&app), Some("Nothing to open"));
}

#[test]
fn gx_on_several_links_picks_one_of_their_urls() {
    let docs = "https://example.org/docs";
    let blog = "https://example.org/blog";
    let code = "https://example.com/code";
    let mut app = opened();
    reset(
        &mut app,
        vec![rich(
            1,
            vec![
                Block::Paragraph(vec![link("docs", docs), text(" and "), link("again", docs)]),
                Block::Quote(vec![Block::Paragraph(vec![link("blog", blog)])]),
                Block::List {
                    ordered: false,
                    start: 1,
                    items: vec![vec![Block::Paragraph(vec![link("code", code)])]],
                },
                Block::Code {
                    language: None,
                    runs: vec![CodeRun {
                        text: "https://example.org/not-a-link".into(),
                        spoiler: false,
                    }],
                },
            ],
        )],
    );
    assert_eq!(gx(&mut app), vec![]);
    let picker = app.picker().unwrap();
    assert_eq!(picker.kind, PickerKind::Links);
    assert_eq!(app.mode_label(None), "PICKER");
    // In order, each URL once.
    assert_eq!(
        picker.items,
        [link_item(docs), link_item(blog), link_item(code)]
    );
    keys(&mut app, "blog");
    assert_eq!(app.picker().unwrap().items.len(), 1);
    assert_eq!(no_timers(keys(&mut app, "<CR>")), vec![open_url(blog)]);
    assert!(app.picker().is_none());
    assert_eq!(info(&app), Some("Opening https://example.org/blog"));
}

#[test]
fn gx_offers_only_web_links_and_the_matrix_links_mxt_reads() {
    let docs = "https://example.org/docs";
    let mut app = opened();
    reset(
        &mut app,
        vec![
            rich(
                1,
                vec![Block::Paragraph(vec![
                    link("mail", "mailto:alice@example.org"),
                    text(" or "),
                    link("the room", "matrix:roomid/b:example.org"),
                ])],
            ),
            rich(
                2,
                vec![Block::Paragraph(vec![
                    link("mail", "mailto:alice@example.org"),
                    text(", "),
                    // A `matrix:` URI with an authority, which mxt does
                    // not read.
                    link("the room", "matrix://example.org/r/room:example.org"),
                    text(", "),
                    link("files", "ftp://example.org/pub"),
                ])],
            ),
            rich(
                3,
                vec![Block::Paragraph(vec![
                    link("mail", "mailto:alice@example.org"),
                    text(" or read "),
                    link("the docs", docs),
                ])],
            ),
        ],
    );
    // The only web link is opened without a picker.
    assert_eq!(gx(&mut app), vec![open_url(docs)]);
    assert!(app.picker().is_none());
    keys(&mut app, "k");
    assert_eq!(gx(&mut app), vec![]);
    assert!(app.picker().is_none());
    assert_eq!(status(&app), Some("Nothing to open"));
    // The only `matrix:` link that mxt reads opens its room in mxt.
    keys(&mut app, "k");
    assert_eq!(
        gx(&mut app),
        vec![
            matrix(MatrixEffect::UnsubscribeTimeline(id(C))),
            matrix(MatrixEffect::SubscribeTimeline(id("!b:example.org"))),
        ]
    );
    assert!(app.picker().is_none());
}

#[test]
fn gx_without_a_link_or_an_attachment_has_nothing_to_open() {
    let mention = Inline::Mention {
        text: "@Alice".into(),
        target: MentionTarget::User(UserId::new("@alice:example.org")),
        url: "https://matrix.to/#/@alice:example.org".into(),
        spoiler: false,
    };
    // No open room, then no item under the cursor.
    let mut app = app();
    keys(&mut app, "<C-w>l");
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(app.status(), None);
    let mut app = opened();
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(app.status(), None);
    reset(
        &mut app,
        vec![
            with_content(1, MessageContent::Redacted),
            rich(2, vec![Block::Paragraph(vec![text("hi "), mention])]),
        ],
    );
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(status(&app), Some("Nothing to open"));
    keys(&mut app, "k");
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(status(&app), Some("Nothing to open"));
    assert!(app.picker().is_none());
}

#[test]
fn gx_and_the_view_refuse_an_attachment_that_is_not_sent_yet() {
    let mut app = opened();
    reset(
        &mut app,
        vec![
            unsent(image(1), "t1"),
            unsent(file(2), "t2"),
            item(local("t3"), "see https://example.org/docs"),
        ],
    );
    // A link needs no remote event.
    assert_eq!(gx(&mut app), vec![open_url("https://example.org/docs")]);
    keys(&mut app, "k");
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(status(&app), Some("Wait until the message is sent"));
    keys(&mut app, "k");
    assert_eq!(gx(&mut app), vec![]);
    assert_eq!(status(&app), Some("Wait until the message is sent"));
    assert_eq!(keys(&mut app, "<CR>"), vec![]);
    assert_eq!(status(&app), Some("Wait until the message is sent"));
    assert!(!app.view_open());
}

#[test]
fn upload_sends_the_file_to_the_open_room() {
    let mut app = app();
    assert_eq!(
        no_timers(keys(&mut app, ":upload /tmp/a b.png<CR>")),
        vec![]
    );
    assert_eq!(app.status().unwrap().kind, StatusKind::Error);
    assert_eq!(status(&app), Some("No room is open"));
    keys(&mut app, "<CR>");
    assert_eq!(
        no_timers(keys(&mut app, ":upload /tmp/a b.png<CR>")),
        vec![matrix(MatrixEffect::Upload {
            timeline: main_of(C),
            path: "/tmp/a b.png".into(),
        })]
    );
}

#[test]
fn the_image_view_fetches_the_image_and_shows_the_one_for_its_item() {
    let mut app = opened();
    reset(&mut app, vec![image(1), image(2)]);
    assert_eq!(keys(&mut app, "<CR>"), vec![image_view(2), fetch(2)]);
    assert!(app.view_open());
    assert_eq!(fetched(&mut app, 1), vec![]);
    assert_eq!(
        fetched(&mut app, 2),
        vec![ui(UiEffect::ShowImage {
            item: remote(2),
            bytes: png(),
        })]
    );
    keys_in(&mut app, "qk", Some(EditorMode::Normal));
    assert_eq!(keys(&mut app, "<CR>"), vec![image_view(1), fetch(1)]);
    assert_eq!(unavailable(&mut app, 1, "too large to preview"), vec![]);
    assert_eq!(info(&app), Some("No image preview: too large to preview"));
}

#[test]
fn with_image_previews_off_the_view_shows_the_image_details_only() {
    let off = Settings {
        image_preview: ImagePreview::Off,
        ..Settings::default()
    };
    let mut app = app_in(off, vec![]);
    keys(&mut app, "<CR>");
    reset(&mut app, vec![image(1)]);
    assert_eq!(keys(&mut app, "<CR>"), vec![image_view(1)]);
    assert!(app.view_open());
}

#[test]
fn a_forced_image_protocol_still_fetches_the_image() {
    let forced = Settings {
        image_preview: ImagePreview::Forced(ImageProtocol::Halfblocks),
        ..Settings::default()
    };
    let mut app = app_in(forced, vec![]);
    keys(&mut app, "<CR>");
    reset(&mut app, vec![image(1)]);
    assert_eq!(keys(&mut app, "<CR>"), vec![image_view(1), fetch(1)]);
}

#[test]
fn an_image_that_arrives_after_its_view_closed_is_dropped() {
    let mut app = opened();
    reset(&mut app, vec![image(1)]);
    keys(&mut app, "<CR>");
    assert_eq!(
        keys_in(&mut app, "q", Some(EditorMode::Normal)),
        vec![ui(UiEffect::CloseView)]
    );
    assert_eq!(fetched(&mut app, 1), vec![]);
    assert_eq!(unavailable(&mut app, 1, "timed out"), vec![]);
    assert_eq!(app.status(), None);
}

#[test]
fn the_view_labels_image_reactions_by_place_fetches_and_shows_their_images() {
    let mut app = opened();
    let reactions = vec![
        group("👍", &["@alice:example.org", ME]),
        group(LIKE, &["@bob:example.org"]),
        group(PARTY, &[ME]),
    ];
    reset(&mut app, vec![reacted(msg(1), reactions)]);
    let image = |label: &str, url: &str| ReactionImage {
        label: label.into(),
        url: url.into(),
    };
    assert_eq!(
        keys(&mut app, "<CR>"),
        vec![
            ui(UiEffect::OpenView(ViewContent::Text {
                text: "message 1".into(),
                matches: Vec::new(),
                previews: Vec::new(),
                reactions: vec![
                    "👍 @alice:example.org, you".into(),
                    "[image 2] @bob:example.org".into(),
                    "[image 3] you".into(),
                ],
                reaction_images: vec![image("[image 2]", LIKE), image("[image 3]", PARTY)],
            })),
            fetch_reaction(LIKE),
            fetch_reaction(PARTY),
        ]
    );
    assert_eq!(
        reaction_fetched(&mut app, LIKE),
        vec![ui(UiEffect::ShowReactionImage {
            url: LIKE.into(),
            bytes: png(),
        })]
    );
    // The image of a key the view does not show, and one after the view
    // closed, are dropped.
    assert_eq!(
        reaction_fetched(&mut app, "mxc://example.org/other"),
        vec![]
    );
    keys_in(&mut app, "q", Some(EditorMode::Normal));
    assert_eq!(reaction_fetched(&mut app, PARTY), vec![]);
}

#[test]
fn an_image_s_view_fetches_its_image_then_its_reactions_images_unless_previews_are_off() {
    let liked = || reacted(image(1), vec![group(LIKE, &["@bob:example.org"])]);
    let view = ui(UiEffect::OpenView(ViewContent::Image {
        item: remote(1),
        name: "cat.png".into(),
        size: Some(2048),
        dimensions: Some((640, 480)),
        reactions: vec!["[image 1] @bob:example.org".into()],
        reaction_images: vec![ReactionImage {
            label: "[image 1]".into(),
            url: LIKE.into(),
        }],
    }));
    let mut app = opened();
    reset(&mut app, vec![liked()]);
    assert_eq!(
        keys(&mut app, "<CR>"),
        vec![view.clone(), fetch(1), fetch_reaction(LIKE)]
    );

    let off = Settings {
        image_preview: ImagePreview::Off,
        ..Settings::default()
    };
    let mut app = app_in(off, vec![]);
    keys(&mut app, "<CR>");
    reset(&mut app, vec![liked()]);
    assert_eq!(keys(&mut app, "<CR>"), vec![view]);
}

#[test]
fn an_image_that_arrives_after_a_help_view_replaced_its_view_is_dropped() {
    let help = Binding::single(Action::HelpCommands);
    let mut app = app_with(vec![(TableId::MessageView, seq("?"), help)]);
    keys(&mut app, "<CR>");
    reset(&mut app, vec![image(1)]);
    assert_eq!(keys(&mut app, "<CR>"), vec![image_view(1), fetch(1)]);
    keys_in(&mut app, "?", Some(EditorMode::Normal));
    assert!(app.view_open());
    assert_eq!(fetched(&mut app, 1), vec![]);
    assert_eq!(unavailable(&mut app, 1, "too large to preview"), vec![]);
    assert_eq!(app.status(), None);
}
