//! Conditions that filter tagged rows by their tags, for any query on the entity.

use sea_orm::{ColumnTrait, Condition, EntityTrait, QueryFilter, Select};

use crate::tag;
use crate::tags::TagInput;
use crate::{Taggable, TAGS};

/// Filters on a [`Taggable`] entity's tags, as conditions for `.filter(...)`.
///
/// Names match a tag's name or slug. A name with no `tag_type` matches plain tags
/// only; the `_of_any_type` variants match tags of every type.
///
/// ```
/// # mod posts { use sea_orm::entity::prelude::*;
/// #   #[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
/// #   #[sea_orm(table_name = "posts")]
/// #   pub struct Model { #[sea_orm(primary_key)] pub id: i32 }
/// #   #[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)] pub enum Relation {}
/// #   impl ActiveModelBehavior for ActiveModel {} }
/// # use sea_orm_taggable::{Morphable, Taggable};
/// # impl Morphable for posts::Entity { const MORPH_TYPE: &'static str = "post"; }
/// # impl Taggable for posts::Entity {}
/// use sea_orm::{EntityTrait, QueryFilter};
/// use sea_orm_taggable::TagFilters;
///
/// let about_rust = posts::Entity::find().filter(posts::Entity::with_any_tags(["rust"], None));
/// let about_both = posts::Entity::find().filter(posts::Entity::with_all_tags(["rust", "loco"], None));
/// ```
pub trait TagFilters: Taggable {
    /// Rows with at least one of `tags`.
    fn with_any_tags(
        tags: impl IntoIterator<Item = impl Into<TagInput>>,
        tag_type: Option<&str>,
    ) -> Condition {
        TAGS.owners_with::<Self>(matching(tags, Types::Only(tag_type)))
    }

    /// Rows with every one of `tags`.
    fn with_all_tags(
        tags: impl IntoIterator<Item = impl Into<TagInput>>,
        tag_type: Option<&str>,
    ) -> Condition {
        every::<Self>(tags, Types::Only(tag_type))
    }

    /// Rows with none of `tags`.
    fn without_tags(
        tags: impl IntoIterator<Item = impl Into<TagInput>>,
        tag_type: Option<&str>,
    ) -> Condition {
        TAGS.owners_without::<Self>(matching(tags, Types::Only(tag_type)))
    }

    /// Rows with at least one of `tags`, whatever their type.
    fn with_any_tags_of_any_type(tags: impl IntoIterator<Item = impl Into<TagInput>>) -> Condition {
        TAGS.owners_with::<Self>(matching(tags, Types::Any))
    }

    /// Rows with every one of `tags`, whatever their type.
    fn with_all_tags_of_any_type(tags: impl IntoIterator<Item = impl Into<TagInput>>) -> Condition {
        every::<Self>(tags, Types::Any)
    }

    /// Rows with at least one tag of one of `tag_types`.
    fn with_any_tags_of_type<'a>(tag_types: impl IntoIterator<Item = &'a str>) -> Condition {
        TAGS.owners_with::<Self>(tag::Entity::find().filter(tag::Column::TagType.is_in(tag_types)))
    }

    /// Rows without any tag.
    #[must_use]
    fn untagged() -> Condition {
        TAGS.owners_without::<Self>(tag::Entity::find())
    }
}

impl<E: Taggable> TagFilters for E {}

/// Which tag types a name may match.
#[derive(Clone, Copy)]
enum Types<'a> {
    /// Tags of every type.
    Any,
    /// Tags of this type; `None` for plain tags.
    Only(Option<&'a str>),
}

/// The tags `inputs` refer to, as a query: by name or slug within `types`, or by id
/// for loaded tags.
fn matching(
    inputs: impl IntoIterator<Item = impl Into<TagInput>>,
    types: Types<'_>,
) -> Select<tag::Entity> {
    let any = inputs.into_iter().fold(Condition::any(), |any, input| {
        any.add(refers_to(&input.into(), types))
    });
    tag::Entity::find().filter(any)
}

/// One condition per tag, all required.
fn every<E: Taggable>(
    inputs: impl IntoIterator<Item = impl Into<TagInput>>,
    types: Types<'_>,
) -> Condition {
    inputs.into_iter().fold(Condition::all(), |all, input| {
        let tag = tag::Entity::find().filter(refers_to(&input.into(), types));
        all.add(TAGS.owners_with::<E>(tag))
    })
}

fn refers_to(input: &TagInput, types: Types<'_>) -> Condition {
    match input {
        TagInput::Tag(tag) => Condition::all().add(tag::Column::Id.eq(tag.id)),
        TagInput::Name(name) => {
            let named = Condition::any()
                .add(tag::Column::Name.eq(name.trim()))
                .add(tag::Column::Slug.eq(name.trim()));
            match types {
                Types::Only(tag_type) => Condition::all().add(named).add(tag::of_type(tag_type)),
                Types::Any => named,
            }
        }
    }
}
