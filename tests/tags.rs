//! Runs on in-memory SQLite by default. Set `TAGGABLE_DATABASE_URL` to a Postgres URL
//! to run the same tests there (one thread: `--test-threads=1`).

#![allow(clippy::empty_enums)] // the test entities declare no SeaORM relations
#![allow(clippy::assert_is_empty)]

use sea_orm::{
    entity::prelude::*, sea_query::Table, ActiveValue::Set, Database, DatabaseConnection,
    QueryOrder,
};
use sea_orm_taggable::{
    count_tags, delete_orphans, load_tags, schema, tag, HasTags, Morphable, TagFilters, Taggable,
};

mod post {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "posts")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i32,
        pub title: String,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

mod video {
    use sea_orm::entity::prelude::*;

    #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    #[sea_orm(table_name = "videos")]
    pub struct Model {
        #[sea_orm(primary_key)]
        pub id: i64,
        pub title: String,
    }

    #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
    pub enum Relation {}

    impl ActiveModelBehavior for ActiveModel {}
}

impl Morphable for post::Entity {
    const MORPH_TYPE: &'static str = "post";
}
impl Taggable for post::Entity {}

impl Morphable for video::Entity {
    const MORPH_TYPE: &'static str = "video";
}
impl Taggable for video::Entity {}

// ---- Setup -----------------------------------------------------------------------

/// The tables come from the crate's own migration statements, so they are tested too.
async fn db() -> DatabaseConnection {
    let url =
        std::env::var("TAGGABLE_DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_string());
    let db = Database::connect(&url).await.unwrap();
    for drop in schema::drop_tables() {
        db.execute(&drop).await.unwrap();
    }
    for table in ["posts", "videos"] {
        db.execute(&Table::drop().table(table).if_exists().to_owned())
            .await
            .unwrap();
    }
    db.execute(&schema::tags_table()).await.unwrap();
    db.execute(&schema::taggables_table()).await.unwrap();
    for index in schema::indexes() {
        db.execute(&index).await.unwrap();
    }
    let builder = sea_orm::Schema::new(db.get_database_backend());
    db.execute(&builder.create_table_from_entity(post::Entity))
        .await
        .unwrap();
    db.execute(&builder.create_table_from_entity(video::Entity))
        .await
        .unwrap();
    db
}

async fn new_post(db: &DatabaseConnection, title: &str) -> post::Model {
    post::ActiveModel {
        title: Set(title.into()),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}

async fn new_video(db: &DatabaseConnection, title: &str) -> video::Model {
    video::ActiveModel {
        title: Set(title.into()),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap()
}

fn names(tags: &[tag::Model]) -> Vec<&str> {
    tags.iter().map(|tag| tag.name.as_str()).collect()
}

async fn tag_names<M: HasTags>(db: &DatabaseConnection, row: &M) -> Vec<String> {
    row.tags()
        .get(db)
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect()
}

async fn titles(db: &DatabaseConnection, condition: sea_orm::Condition) -> Vec<String> {
    post::Entity::find()
        .filter(condition)
        .order_by_asc(post::Column::Id)
        .all(db)
        .await
        .unwrap()
        .into_iter()
        .map(|post| post.title)
        .collect()
}

// ---- Tags ------------------------------------------------------------------------------

#[tokio::test]
async fn a_new_tag_gets_a_slug_timestamps_and_the_next_position_in_its_type() {
    let db = db().await;

    let tags = tag::Entity::find_or_create(&db, ["Rust for PHP", "Loco"], None)
        .await
        .unwrap();
    let typed = tag::Entity::find_or_create(&db, ["Beginner"], Some("level"))
        .await
        .unwrap();

    assert_eq!(tags[0].slug, "rust-for-php");
    assert_eq!((tags[0].order_column, tags[1].order_column), (1, 2));
    assert_eq!(
        (typed[0].order_column, typed[0].tag_type.as_deref()),
        (1, Some("level"))
    );
    assert_eq!(tags[0].created_at, tags[0].updated_at);
}

#[tokio::test]
async fn find_or_create_reuses_tags_by_name_or_slug_within_the_type() {
    let db = db().await;
    let first = tag::Entity::find_or_create(&db, ["SeaORM"], None)
        .await
        .unwrap();

    let again = tag::Entity::find_or_create(&db, ["seaorm", " SeaORM ", "SeaORM"], None)
        .await
        .unwrap();
    let other_type = tag::Entity::find_or_create(&db, ["SeaORM"], Some("library"))
        .await
        .unwrap();

    assert_eq!(
        again, first,
        "slug and trimmed name find the same tag, once"
    );
    assert_ne!(other_type[0].id, first[0].id);
    assert_eq!(other_type[0].slug, "seaorm", "slugs are unique per type");
    assert_eq!(tag::Entity::find().count(&db).await.unwrap(), 2);
}

#[tokio::test]
async fn the_same_name_twice_in_one_type_gets_a_suffixed_slug() {
    let db = db().await;
    let first = tag::ActiveModel {
        name: Set("C++".into()),
        ..Default::default()
    }
    .insert(&db)
    .await
    .unwrap();
    let second = tag::ActiveModel {
        name: Set("C".into()),
        ..Default::default()
    }
    .insert(&db)
    .await
    .unwrap();

    assert_eq!((first.slug.as_str(), second.slug.as_str()), ("c", "c-1"));
}

#[tokio::test]
async fn renaming_a_tag_updates_its_slug() {
    let db = db().await;
    let tag = tag::Entity::find_or_create(&db, ["Old"], None)
        .await
        .unwrap()
        .remove(0);

    let mut renamed: tag::ActiveModel = tag.into();
    renamed.name = Set("New Name".into());
    let renamed = renamed.update(&db).await.unwrap();

    assert_eq!(renamed.slug, "new-name");
}

#[tokio::test]
async fn lookups_by_string_type_and_text() {
    let db = db().await;
    tag::Entity::find_or_create(&db, ["Rust", "Ruby"], None)
        .await
        .unwrap();
    tag::Entity::find_or_create(&db, ["Rust"], Some("language"))
        .await
        .unwrap();
    tag::Entity::find_or_create(&db, ["Expert"], Some("level"))
        .await
        .unwrap();

    let plain = tag::Entity::find_from_string(&db, "rust", None)
        .await
        .unwrap()
        .unwrap();
    let missing = tag::Entity::find_from_string(&db, "Expert", None)
        .await
        .unwrap();
    let many = tag::Entity::find_many_from_string(&db, ["ruby", "rust", "nope"], None)
        .await
        .unwrap();
    let any_type = tag::Entity::find_from_string_of_any_type(&db, "Rust")
        .await
        .unwrap();
    let containing = tag::Entity::containing("RU").all(&db).await.unwrap();
    let levels = tag::Entity::with_type(Some("level"))
        .all(&db)
        .await
        .unwrap();

    assert_eq!(plain.tag_type, None);
    assert_eq!(missing, None);
    assert_eq!(names(&many), ["Rust", "Ruby"]);
    assert_eq!(any_type.len(), 2);
    assert_eq!(containing.len(), 3);
    assert_eq!(names(&levels), ["Expert"]);
    assert_eq!(
        tag::Entity::types(&db).await.unwrap(),
        ["language", "level"]
    );
}

#[tokio::test]
async fn containing_treats_like_wildcards_as_plain_text() {
    let db = db().await;
    tag::Entity::find_or_create(&db, ["100% Rust", "1000 Rust"], None)
        .await
        .unwrap();

    let found = tag::Entity::containing("0%").all(&db).await.unwrap();

    assert_eq!(names(&found), ["100% Rust"]);
}

#[tokio::test]
async fn tags_can_be_reordered_within_their_type() {
    let db = db().await;
    let tags = tag::Entity::find_or_create(&db, ["a", "b", "c"], None)
        .await
        .unwrap();
    let order = |db: &DatabaseConnection| {
        let db = db.clone();
        async move {
            names(&tag::Entity::with_type(None).all(&db).await.unwrap())
                .iter()
                .map(|n| (*n).to_string())
                .collect::<Vec<_>>()
        }
    };

    tags[2].move_to_start(&db).await.unwrap();
    assert_eq!(order(&db).await, ["c", "a", "b"]);

    let a = tag::Entity::find_from_string(&db, "a", None)
        .await
        .unwrap()
        .unwrap();
    a.move_to_end(&db).await.unwrap();
    assert_eq!(order(&db).await, ["c", "b", "a"]);

    let b = tag::Entity::find_from_string(&db, "b", None)
        .await
        .unwrap()
        .unwrap();
    b.move_order_up(&db).await.unwrap();
    assert_eq!(order(&db).await, ["b", "c", "a"]);

    let c = tag::Entity::find_from_string(&db, "c", None)
        .await
        .unwrap()
        .unwrap();
    c.move_order_down(&db).await.unwrap();
    assert_eq!(order(&db).await, ["b", "a", "c"]);

    tag::Entity::set_new_order(&db, [tags[0].id, tags[1].id, tags[2].id])
        .await
        .unwrap();
    assert_eq!(order(&db).await, ["a", "b", "c"]);

    let a = tag::Entity::find_from_string(&db, "a", None)
        .await
        .unwrap()
        .unwrap();
    a.move_order_up(&db).await.unwrap();
    assert_eq!(
        order(&db).await,
        ["a", "b", "c"],
        "the first tag stays first"
    );
}

// ---- Tagging rows ---------------------------------------------------------------------

#[tokio::test]
async fn attach_creates_tags_and_keeps_the_rows_own_order() {
    let db = db().await;
    let post = new_post(&db, "Post").await;

    let attached = post
        .tags()
        .attach(&db, ["SeaORM", "Rust"], None)
        .await
        .unwrap();
    post.tags()
        .attach(&db, ["rust", "Loco"], None)
        .await
        .unwrap();

    assert_eq!(names(&attached), ["SeaORM", "Rust"]);
    assert_eq!(tag_names(&db, &post).await, ["SeaORM", "Rust", "Loco"]);
    assert_eq!(tag::Entity::find().count(&db).await.unwrap(), 3);
}

#[tokio::test]
async fn typed_tags_are_kept_apart_from_plain_ones() {
    let db = db().await;
    let post = new_post(&db, "Post").await;

    post.tags().attach(&db, ["Rust"], None).await.unwrap();
    post.tags()
        .attach(&db, ["Beginner"], Some("level"))
        .await
        .unwrap();

    let plain = post.tags().of_type(&db, None).await.unwrap();
    let levels = post.tags().of_type(&db, Some("level")).await.unwrap();
    assert_eq!(
        (names(&plain), names(&levels)),
        (vec!["Rust"], vec!["Beginner"])
    );
    assert!(post.tags().has(&db, "rust", None).await.unwrap());
    assert!(!post.tags().has(&db, "Beginner", None).await.unwrap());
    assert!(post
        .tags()
        .has(&db, "beginner", Some("level"))
        .await
        .unwrap());
    assert!(!post.tags().has(&db, "Unknown", None).await.unwrap());
}

#[tokio::test]
async fn a_loaded_tag_of_another_type_is_refused() {
    let db = db().await;
    let post = new_post(&db, "Post").await;
    let level = tag::Entity::find_or_create(&db, ["Beginner"], Some("level"))
        .await
        .unwrap();

    let error = post.tags().attach(&db, &level, None).await.unwrap_err();

    assert!(error.to_string().contains("is of type"), "{error}");
    assert!(post.tags().attach(&db, &level, Some("level")).await.is_ok());
}

#[tokio::test]
async fn detach_removes_named_tags_and_ignores_unknown_ones() {
    let db = db().await;
    let post = new_post(&db, "Post").await;
    post.tags()
        .attach(&db, ["a", "b", "c"], None)
        .await
        .unwrap();

    assert_eq!(
        post.tags()
            .detach(&db, ["b", "missing"], None)
            .await
            .unwrap(),
        1
    );
    assert_eq!(tag_names(&db, &post).await, ["a", "c"]);
    assert_eq!(post.tags().detach_all(&db).await.unwrap(), 2);
    assert!(tag_names(&db, &post).await.is_empty());
    assert_eq!(
        tag::Entity::find().count(&db).await.unwrap(),
        3,
        "tags outlive their use"
    );
}

#[tokio::test]
async fn sync_replaces_tags_of_every_type_and_sync_type_only_one() {
    let db = db().await;
    let post = new_post(&db, "Post").await;
    post.tags().attach(&db, ["Rust", "Go"], None).await.unwrap();
    post.tags()
        .attach(&db, ["Beginner"], Some("level"))
        .await
        .unwrap();

    let typed = post
        .tags()
        .sync_type(&db, ["Expert"], Some("level"))
        .await
        .unwrap();
    assert_eq!(typed.detached.len(), 1);
    assert_eq!(tag_names(&db, &post).await, ["Rust", "Go", "Expert"]);

    let all = post.tags().sync(&db, ["Loco", "Rust"]).await.unwrap();
    assert_eq!((all.attached.len(), all.detached.len()), (1, 2));
    assert_eq!(tag_names(&db, &post).await, ["Loco", "Rust"]);

    let rust = tag::Entity::find_from_string(&db, "Rust", None)
        .await
        .unwrap()
        .unwrap();
    post.tags().sync_ids(&db, [rust.id]).await.unwrap();
    assert_eq!(tag_names(&db, &post).await, ["Rust"]);
}

#[tokio::test]
async fn deleting_a_tag_removes_it_from_every_row() {
    let db = db().await;
    let post = new_post(&db, "Post").await;
    post.tags().attach(&db, ["Rust", "Go"], None).await.unwrap();

    tag::Entity::find_from_string(&db, "Go", None)
        .await
        .unwrap()
        .unwrap()
        .delete(&db)
        .await
        .unwrap();

    assert_eq!(tag_names(&db, &post).await, ["Rust"]);
}

#[tokio::test]
async fn posts_and_videos_with_the_same_key_have_their_own_tags() {
    let db = db().await;
    let post = new_post(&db, "Post").await;
    let video = new_video(&db, "Video").await;
    post.tags().attach(&db, ["Rust"], None).await.unwrap();
    video.tags().attach(&db, ["Go"], None).await.unwrap();

    assert_eq!(tag_names(&db, &post).await, ["Rust"]);
    assert_eq!(tag_names(&db, &video).await, ["Go"]);

    let rust = tag::Entity::find_from_string(&db, "Rust", None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        rust.tagged::<post::Entity>()
            .unwrap()
            .count(&db)
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        rust.tagged::<video::Entity>()
            .unwrap()
            .count(&db)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn load_and_count_tags_for_a_page_of_rows() {
    let db = db().await;
    let first = new_post(&db, "First").await;
    let bare = new_post(&db, "Bare").await;
    first.tags().attach(&db, ["b", "a"], None).await.unwrap();
    let rows = [first, bare];

    let loaded = load_tags(&db, &rows).await.unwrap();
    let counts = count_tags(&db, &rows).await.unwrap();

    assert_eq!(
        loaded
            .iter()
            .map(|tags| names(tags).join(","))
            .collect::<Vec<_>>(),
        ["b,a", ""]
    );
    assert_eq!(counts, [2, 0]);
}

#[tokio::test]
async fn delete_orphans_cleans_pivot_rows_of_deleted_posts() {
    let db = db().await;
    let kept = new_post(&db, "Kept").await;
    let gone = new_post(&db, "Gone").await;
    kept.tags().attach(&db, ["Rust"], None).await.unwrap();
    gone.tags().attach(&db, ["Rust"], None).await.unwrap();
    gone.delete(&db).await.unwrap();

    assert_eq!(delete_orphans::<post::Entity, _>(&db).await.unwrap(), 1);
    assert_eq!(tag_names(&db, &kept).await, ["Rust"]);
}

// ---- Filters --------------------------------------------------------------------------

#[tokio::test]
async fn filters_find_rows_by_their_tags() {
    let db = db().await;
    let both = new_post(&db, "Both").await;
    let rust = new_post(&db, "Rust only").await;
    let typed = new_post(&db, "Typed").await;
    new_post(&db, "None").await;
    both.tags()
        .attach(&db, ["Rust", "Loco"], None)
        .await
        .unwrap();
    rust.tags().attach(&db, ["Rust"], None).await.unwrap();
    typed
        .tags()
        .attach(&db, ["Rust"], Some("language"))
        .await
        .unwrap();

    assert_eq!(
        titles(&db, post::Entity::with_any_tags(["rust", "loco"], None)).await,
        ["Both", "Rust only"]
    );
    assert_eq!(
        titles(&db, post::Entity::with_all_tags(["rust", "loco"], None)).await,
        ["Both"]
    );
    assert_eq!(
        titles(&db, post::Entity::without_tags(["loco"], None)).await,
        ["Rust only", "Typed", "None"]
    );
    assert_eq!(
        titles(&db, post::Entity::with_any_tags(["rust"], Some("language"))).await,
        ["Typed"]
    );
    assert_eq!(
        titles(&db, post::Entity::with_any_tags_of_any_type(["rust"])).await,
        ["Both", "Rust only", "Typed"]
    );
    assert_eq!(
        titles(
            &db,
            post::Entity::with_all_tags_of_any_type(["rust", "loco"])
        )
        .await,
        ["Both"]
    );
    assert_eq!(
        titles(&db, post::Entity::with_any_tags_of_type(["language"])).await,
        ["Typed"]
    );
    assert_eq!(titles(&db, post::Entity::untagged()).await, ["None"]);
    assert!(
        titles(&db, post::Entity::with_all_tags(["rust", "missing"], None))
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn filters_accept_loaded_tags() {
    let db = db().await;
    let post = new_post(&db, "Post").await;
    let tags = post.tags().attach(&db, ["Rust"], None).await.unwrap();

    assert_eq!(
        titles(&db, post::Entity::with_any_tags(&tags, None)).await,
        ["Post"]
    );
}

// ---- Regressions found in review ------------------------------------------------------

#[tokio::test]
async fn move_order_up_swaps_with_the_tag_just_before() {
    let db = db().await;
    tag::Entity::find_or_create(&db, ["a", "b", "c", "d"], None)
        .await
        .unwrap();
    let d = tag::Entity::find_from_string(&db, "d", None)
        .await
        .unwrap()
        .unwrap();

    d.move_order_up(&db).await.unwrap();

    let order = tag::Entity::with_type(None).all(&db).await.unwrap();
    assert_eq!(names(&order), ["a", "b", "d", "c"]);
}

#[tokio::test]
async fn find_or_create_ignores_case_in_names() {
    let db = db().await;
    let rust = tag::Entity::find_or_create(&db, ["Rust"], None)
        .await
        .unwrap();

    let again = tag::Entity::find_or_create(&db, ["RUST", "rust "], None)
        .await
        .unwrap();

    assert_eq!(again, rust);
    assert_eq!(tag::Entity::find().count(&db).await.unwrap(), 1);
}

#[tokio::test]
async fn sync_accepts_loaded_tags_of_any_type() {
    let db = db().await;
    let post = new_post(&db, "Post").await;
    let level = tag::Entity::find_or_create(&db, ["Beginner"], Some("level"))
        .await
        .unwrap();

    post.tags().sync(&db, &level).await.unwrap();

    assert_eq!(tag_names(&db, &post).await, ["Beginner"]);
}

#[tokio::test]
async fn sync_type_leaves_the_other_tags_and_their_order_alone() {
    let db = db().await;
    let post = new_post(&db, "Post").await;
    post.tags().attach(&db, ["a"], None).await.unwrap();
    post.tags()
        .attach(&db, ["L1"], Some("level"))
        .await
        .unwrap();
    post.tags().attach(&db, ["b"], None).await.unwrap();

    let changes = post
        .tags()
        .sync_type(&db, ["L2"], Some("level"))
        .await
        .unwrap();

    assert!(changes.updated.is_empty());
    assert_eq!((changes.attached.len(), changes.detached.len()), (1, 1));
    assert_eq!(tag_names(&db, &post).await, ["a", "b", "L2"]);
}

#[tokio::test]
async fn a_tag_moved_to_another_type_goes_last_there() {
    let db = db().await;
    tag::Entity::find_or_create(&db, ["x", "y"], Some("level"))
        .await
        .unwrap();
    let plain = tag::Entity::find_or_create(&db, ["z"], None)
        .await
        .unwrap()
        .remove(0);
    assert_eq!(plain.order_column, 1);

    let mut moved: tag::ActiveModel = plain.into();
    moved.tag_type = Set(Some("level".into()));
    let moved = moved.update(&db).await.unwrap();

    assert_eq!(moved.order_column, 3);
}
