# The Supabase project of the swim club and the settings that would otherwise be made by hand.

terraform {
  required_version = ">= 1.11"

  required_providers {
    supabase = {
      source  = "supabase/supabase"
      version = "~> 1.13"
    }
  }

  backend "s3" {
    bucket       = "marram-swim-club-state"
    key          = "supabase.tfstate"
    region       = "eu-west-1"
    encrypt      = true
    use_lockfile = true
  }
}

variable "organization_id" {
  description = "The slug of the club's organization in Supabase."
  type        = string
}

variable "database_password" {
  description = "Kept in the club's password manager."
  type        = string
  sensitive   = true
  ephemeral   = true
}

variable "smtp_password" {
  description = "The key of the mail service, for the confirmation emails."
  type        = string
  sensitive   = true
}

# The access token comes from SUPABASE_ACCESS_TOKEN.
provider "supabase" {}

resource "supabase_project" "club" {
  organization_id              = var.organization_id
  name                         = "marram-swim-club"
  region                       = "eu-west-1"
  instance_size                = "small"
  database_password_wo         = var.database_password
  database_password_wo_version = 1

  lifecycle {
    prevent_destroy = true
  }
}

resource "supabase_settings" "club" {
  project_ref     = supabase_project.club.id
  ssl_enforcement = true

  api = jsonencode({
    db_schema            = "public"
    db_extra_search_path = "public"
    max_rows             = 500
  })

  auth = jsonencode({
    site_url                              = "https://members.marram-swim.example"
    uri_allow_list                        = "https://members.marram-swim.example/new-password"
    jwt_exp                               = 3600
    mailer_autoconfirm                    = false
    mailer_otp_exp                        = 3600
    mailer_secure_email_change_enabled    = true
    password_min_length                   = 12
    refresh_token_rotation_enabled        = true
    security_refresh_token_reuse_interval = 10
    smtp_admin_email                      = "office@marram-swim.example"
    smtp_host                             = "smtp.postmarkapp.com"
    smtp_port                             = "587"
    smtp_user                             = "marram-swim"
    smtp_pass                             = var.smtp_password
    smtp_sender_name                      = "Marram Swim Club"
  })
}

output "project_url" {
  description = "For VITE_SUPABASE_URL in the build of the members' pages."
  value       = "https://${supabase_project.club.id}.supabase.co"
}
