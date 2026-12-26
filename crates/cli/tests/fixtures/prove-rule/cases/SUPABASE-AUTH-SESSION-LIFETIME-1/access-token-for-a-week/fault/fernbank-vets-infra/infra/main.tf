# The two hosted Supabase projects of Fernbank Vets: the portal, where pet owners book and read the
# notes of a visit, and the rounds app of the vets who drive to the farms.

terraform {
  required_version = ">= 1.11"

  required_providers {
    supabase = {
      source  = "supabase/supabase"
      version = "~> 1.0"
    }
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.0"
    }
  }

  backend "s3" {
    bucket       = "fernbank-vets-terraform"
    key          = "supabase/terraform.tfstate"
    region       = "eu-west-2"
    encrypt      = true
    use_lockfile = true
  }
}

provider "supabase" {}

provider "aws" {
  region = "eu-west-2"
}

variable "organization" {
  description = "Slug of the practice's Supabase organization."
  type        = string
}

variable "practice_network" {
  description = "Address range of the practice, from which the database may be reached."
  type        = string
}

variable "portal_database_password" {
  type      = string
  sensitive = true
  ephemeral = true
}

variable "rounds_database_password" {
  type      = string
  sensitive = true
  ephemeral = true
}

variable "smtp_password" {
  description = "Password of the mail account that sends the sign-in mails."
  type        = string
  sensitive   = true
}

locals {
  region = "eu-west-2"

  mail = {
    smtp_host        = "smtp.eu.mailgun.org"
    smtp_port        = "587"
    smtp_user        = "accounts@mail.fernbank-vets.example"
    smtp_pass        = var.smtp_password
    smtp_admin_email = "accounts@fernbank-vets.example"
    smtp_sender_name = "Fernbank Vets"
  }
}

# Portal for pet owners ----------------------------------------------------------------------------

resource "supabase_project" "portal" {
  organization_id              = var.organization
  name                         = "fernbank-portal"
  region                       = local.region
  instance_size                = "small"
  database_password_wo         = var.portal_database_password
  database_password_wo_version = 2

  lifecycle {
    prevent_destroy = true
  }
}

resource "supabase_settings" "portal" {
  project_ref     = supabase_project.portal.id
  ssl_enforcement = true

  api = jsonencode({
    db_schema            = "public,storage,graphql_public"
    db_extra_search_path = "public,extensions"
    max_rows             = 500
  })

  network = jsonencode({
    restrictions = [var.practice_network]
  })

  auth = jsonencode(merge(local.mail, {
    site_url                              = "https://portal.fernbank-vets.example"
    uri_allow_list                        = "https://portal.fernbank-vets.example/signed-in"
    disable_signup                        = false
    mailer_autoconfirm                    = false
    mailer_otp_exp                        = 1800
    password_min_length                   = 10
    password_hibp_enabled                 = true
    jwt_exp                               = 604800
    refresh_token_rotation_enabled        = true
    security_refresh_token_reuse_interval = 10
    rate_limit_email_sent                 = 120
  }))

  storage = jsonencode({
    fileSizeLimit = 20971520
  })
}

resource "supabase_apikey" "portal_browser" {
  project_ref = supabase_project.portal.id
  name        = "portal_browser"
  type        = "publishable"
  description = "Pages of the portal"
}

resource "supabase_apikey" "portal_reminders" {
  project_ref = supabase_project.portal.id
  name        = "portal_reminders"
  description = "Nightly job that reminds owners of vaccinations"
}

resource "aws_ssm_parameter" "portal_reminders_key" {
  name  = "/fernbank/portal/reminders-key"
  type  = "SecureString"
  value = supabase_apikey.portal_reminders.api_key
}

# Rounds app of the vets ---------------------------------------------------------------------------

resource "supabase_project" "rounds" {
  organization_id              = var.organization
  name                         = "fernbank-rounds"
  region                       = local.region
  instance_size                = "micro"
  database_password_wo         = var.rounds_database_password
  database_password_wo_version = 1

  lifecycle {
    prevent_destroy = true
  }
}

# The vets are out of reach of the network for most of a round, so their tablets renew the sign-in
# in the morning at the practice.
resource "supabase_settings" "rounds" {
  project_ref     = supabase_project.rounds.id
  ssl_enforcement = true

  api = jsonencode({
    db_schema            = "public,storage"
    db_extra_search_path = "public,extensions"
    max_rows             = 1000
  })

  network = jsonencode({
    restrictions = [var.practice_network]
  })

  auth = jsonencode(merge(local.mail, {
    site_url                              = "https://rounds.fernbank-vets.example"
    disable_signup                        = true
    mailer_autoconfirm                    = false
    password_min_length                   = 12
    password_hibp_enabled                 = true
    mfa_totp_enroll_enabled               = true
    mfa_totp_verify_enabled               = true
    jwt_exp                               = 86400
    refresh_token_rotation_enabled        = true
    security_refresh_token_reuse_interval = 10
  }))
}

resource "supabase_apikey" "rounds_tablets" {
  project_ref = supabase_project.rounds.id
  name        = "rounds_tablets"
  type        = "publishable"
  description = "Tablets in the cars"
}

output "portal_url" {
  value = "https://${supabase_project.portal.id}.supabase.co"
}

output "rounds_url" {
  value = "https://${supabase_project.rounds.id}.supabase.co"
}

output "browser_keys" {
  description = "Publishable keys for the builds of the two apps."
  sensitive   = true
  value = {
    portal = supabase_apikey.portal_browser.api_key
    rounds = supabase_apikey.rounds_tablets.api_key
  }
}
