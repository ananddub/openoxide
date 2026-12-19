use crate::models::WorkspaceRole;

#[laravel::input]
#[validate(authenticated)]
pub struct SaveWorkspace {
    #[validate(required, max_length(80))]
    pub name: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SwitchWorkspace {
    pub workspace_id: u64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct InviteMember {
    #[transform(lowercase)]
    #[validate(required, email, max_length(200))]
    pub email: String,
    pub role: WorkspaceRole,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ChangeMemberRole {
    pub role: WorkspaceRole,
}

/// A JPEG, PNG, GIF, BMP or WebP image. SVG is refused: it can carry script.
#[laravel::input]
#[validate(authenticated)]
pub struct SaveWorkspacePhoto {
    #[validate(required, image, max_kilobytes(2048))]
    pub photo: laravel::http::UploadedFile,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StarWorkspace {
    pub starred: bool,
}
