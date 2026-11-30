//! The tags of one row: reading, attaching, detaching and syncing them.

use sea_orm::{ConnectionTrait, DbErr, ModelTrait, QueryFilter, Select};
use sea_orm_relations_kit::{Changes, Key};

use crate::tag;
use crate::{Taggable, TAGS};

/// A tag given by name (or slug), or a tag already loaded.
#[derive(Clone, Debug)]
pub enum TagInput {
    /// A name or slug; attaching creates the tag when it does not exist.
    Name(String),
    /// A loaded tag.
    Tag(tag::Model),
}

impl From<&str> for TagInput {
    fn from(name: &str) -> Self {
        Self::Name(name.to_string())
    }
}

impl From<String> for TagInput {
    fn from(name: String) -> Self {
        Self::Name(name)
    }
}

impl From<&String> for TagInput {
    fn from(name: &String) -> Self {
        Self::Name(name.clone())
    }
}

impl From<tag::Model> for TagInput {
    fn from(tag: tag::Model) -> Self {
        Self::Tag(tag)
    }
}

impl From<&tag::Model> for TagInput {
    fn from(tag: &tag::Model) -> Self {
        Self::Tag(tag.clone())
    }
}

/// Gives every model of a [`Taggable`] entity a [`tags`](HasTags::tags) handle.
pub trait HasTags: ModelTrait<Entity: Taggable> + Sync + Sized {
    /// The tags of this row.
    ///
    /// ```no_run
    /// # mod posts { use sea_orm::entity::prelude::*;
    /// #   #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
    /// #   #[sea_orm(table_name = "posts")]
    /// #   pub struct Model { #[sea_orm(primary_key)] pub id: i32 }
    /// #   #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)] pub enum Relation {}
    /// #   impl ActiveModelBehavior for ActiveModel {} }
    /// # use sea_orm_taggable::{Morphable, Taggable};
    /// # impl Morphable for posts::Entity { const MORPH_TYPE: &'static str = "post"; }
    /// # impl Taggable for posts::Entity {}
    /// use sea_orm::{DatabaseConnection, DbErr};
    /// use sea_orm_taggable::HasTags;
    ///
    /// async fn tag_it(db: &DatabaseConnection, post: &posts::Model) -> Result<(), DbErr> {
    ///     post.tags().attach(db, ["Rust", "SeaORM"], None).await?;
    ///     post.tags().sync(db, ["Rust", "Loco"]).await?;
    ///     let names: Vec<String> = post.tags().get(db).await?.into_iter().map(|t| t.name).collect();
    ///     assert_eq!(names, ["Rust", "Loco"]);
    ///     Ok(())
    /// }
    /// ```
    fn tags(&self) -> Tags<'_, Self> {
        Tags { owner: self }
    }
}

impl<M: ModelTrait<Entity: Taggable> + Sync> HasTags for M {}

/// The tags of one row, from [`HasTags::tags`].
///
/// Tags come back in the row's own order: the order they were attached in, or the
/// order last given to [`sync`](Self::sync).
#[derive(Clone, Copy, Debug)]
pub struct Tags<'a, M> {
    owner: &'a M,
}

impl<M: ModelTrait<Entity: Taggable> + Sync> Tags<'_, M> {
    /// The tags, as a query to filter further.
    ///
    /// # Errors
    ///
    /// When the row has no primary key.
    pub fn query(&self) -> Result<Select<tag::Entity>, DbErr> {
        TAGS.find_for(self.owner)
    }

    /// All the tags, of every type.
    ///
    /// # Errors
    ///
    /// On a database error.
    pub async fn get<C: ConnectionTrait>(&self, db: &C) -> Result<Vec<tag::Model>, DbErr> {
        self.query()?.all(db).await
    }

    /// The tags of one type; `None` for plain tags.
    ///
    /// # Errors
    ///
    /// On a database error.
    pub async fn of_type<C: ConnectionTrait>(
        &self,
        db: &C,
        tag_type: Option<&str>,
    ) -> Result<Vec<tag::Model>, DbErr> {
        self.query()?.filter(tag::of_type(tag_type)).all(db).await
    }

    /// Attaches tags of `tag_type`, creating named ones that do not exist yet. Tags
    /// already on the row stay where they are; new ones go last. Returns the tags
    /// given, in order.
    ///
    /// # Errors
    ///
    /// On a database error, or when a loaded tag is of another type.
    pub async fn attach<C: ConnectionTrait>(
        &self,
        db: &C,
        tags: impl IntoIterator<Item = impl Into<TagInput>> + Send,
        tag_type: Option<&str>,
    ) -> Result<Vec<tag::Model>, DbErr> {
        let tags = resolve(db, tags, tag_type, Missing::Create, Loaded::SameType).await?;
        TAGS.attach(db, self.owner, tags.iter().map(tag::Model::key))
            .await?;
        Ok(tags)
    }

    /// Detaches tags of `tag_type`; names that match no tag are ignored. Returns how
    /// many were on the row.
    ///
    /// # Errors
    ///
    /// On a database error, or when a loaded tag is of another type.
    pub async fn detach<C: ConnectionTrait>(
        &self,
        db: &C,
        tags: impl IntoIterator<Item = impl Into<TagInput>> + Send,
        tag_type: Option<&str>,
    ) -> Result<u64, DbErr> {
        let tags = resolve(db, tags, tag_type, Missing::Skip, Loaded::SameType).await?;
        TAGS.detach(db, self.owner, tags.iter().map(tag::Model::key))
            .await
    }

    /// Detaches every tag, for the row's delete hook: the pivot has no foreign key to
    /// the row, so the database cannot do it.
    ///
    /// # Errors
    ///
    /// On a database error.
    pub async fn detach_all<C: ConnectionTrait>(&self, db: &C) -> Result<u64, DbErr> {
        TAGS.detach_all(db, self.owner).await
    }

    /// Makes `tags`, in this order, all the row's tags: tags of every type not listed
    /// are detached. Names are plain tags; loaded tags may be of any type.
    ///
    /// # Errors
    ///
    /// On a database error.
    pub async fn sync<C: ConnectionTrait>(
        &self,
        db: &C,
        tags: impl IntoIterator<Item = impl Into<TagInput>> + Send,
    ) -> Result<Changes, DbErr> {
        let tags = resolve(db, tags, None, Missing::Create, Loaded::AnyType).await?;
        TAGS.sync(db, self.owner, tags.iter().map(tag::Model::key))
            .await
    }

    /// Makes `tags` the row's tags of `tag_type`: detaches the others of that type and
    /// attaches the new ones last. Tags of other types are not touched.
    ///
    /// # Errors
    ///
    /// On a database error, or when a loaded tag is of another type.
    pub async fn sync_type<C: ConnectionTrait>(
        &self,
        db: &C,
        tags: impl IntoIterator<Item = impl Into<TagInput>> + Send,
        tag_type: Option<&str>,
    ) -> Result<Changes, DbErr> {
        let wanted = resolve(db, tags, tag_type, Missing::Create, Loaded::SameType).await?;
        let wanted_keys: Vec<Key> = wanted.iter().map(tag::Model::key).collect();
        let detached: Vec<Key> = self
            .of_type(db, tag_type)
            .await?
            .iter()
            .map(tag::Model::key)
            .filter(|key| !wanted_keys.contains(key))
            .collect();
        TAGS.detach(db, self.owner, detached.clone()).await?;
        let attached = TAGS.attach(db, self.owner, wanted_keys).await?;
        Ok(Changes {
            attached,
            detached,
            updated: Vec::new(),
        })
    }

    /// Makes the tags with `ids`, in this order, all the row's tags.
    ///
    /// # Errors
    ///
    /// On a database error.
    pub async fn sync_ids<C: ConnectionTrait>(
        &self,
        db: &C,
        ids: impl IntoIterator<Item = i64> + Send,
    ) -> Result<Changes, DbErr> {
        TAGS.sync(db, self.owner, ids).await
    }

    /// Whether the row has the tag, given by name, slug or as a loaded tag.
    ///
    /// # Errors
    ///
    /// On a database error, or when a loaded tag is of another type.
    pub async fn has<C: ConnectionTrait>(
        &self,
        db: &C,
        tag: impl Into<TagInput> + Send,
        tag_type: Option<&str>,
    ) -> Result<bool, DbErr> {
        let Some(tag) = resolve(db, [tag], tag_type, Missing::Skip, Loaded::SameType)
            .await?
            .pop()
        else {
            return Ok(false);
        };
        Ok(TAGS.keys_for(db, self.owner).await?.contains(&tag.key()))
    }
}

/// Which loaded tags are accepted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Loaded {
    /// Only tags of the requested type.
    SameType,
    /// Tags of any type.
    AnyType,
}

/// What to do with a name that matches no tag.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Missing {
    Create,
    Skip,
}

/// The tags `inputs` refer to, in order and without repeats.
async fn resolve<C: ConnectionTrait>(
    db: &C,
    inputs: impl IntoIterator<Item = impl Into<TagInput>> + Send,
    tag_type: Option<&str>,
    missing: Missing,
    loaded: Loaded,
) -> Result<Vec<tag::Model>, DbErr> {
    let inputs: Vec<TagInput> = inputs.into_iter().map(Into::into).collect();
    let mut tags: Vec<tag::Model> = Vec::with_capacity(inputs.len());
    for input in inputs {
        let found = match input {
            TagInput::Tag(tag) => {
                if loaded == Loaded::SameType && tag.tag_type.as_deref() != tag_type {
                    return Err(DbErr::Custom(format!(
                        "the tag `{}` is of type {:?}, not {tag_type:?}",
                        tag.name, tag.tag_type
                    )));
                }
                Some(tag)
            }
            TagInput::Name(name) if missing == Missing::Create => {
                tag::Entity::find_or_create(db, [name], tag_type)
                    .await?
                    .pop()
            }
            TagInput::Name(name) => tag::Entity::find_from_string(db, &name, tag_type).await?,
        };
        if let Some(tag) = found {
            if !tags.iter().any(|seen| seen.id == tag.id) {
                tags.push(tag);
            }
        }
    }
    Ok(tags)
}
