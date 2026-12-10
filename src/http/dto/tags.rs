use crate::models::Tag;

#[laravel::input]
pub struct SaveTag {
    #[validate(required, max_length(60))]
    pub name: String,
    #[validate(max_length(32))]
    pub color: Option<String>,
    #[validate(max_length(500))]
    pub description: Option<String>,
}

unique_name_per_user!(SaveTag, Tag, "tag", "A tag with this name already exists.");
