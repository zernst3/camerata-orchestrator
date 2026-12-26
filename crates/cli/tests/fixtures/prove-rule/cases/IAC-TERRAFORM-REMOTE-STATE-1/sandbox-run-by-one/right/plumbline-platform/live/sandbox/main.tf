terraform {
  required_version = ">= 1.15"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.75"
    }
  }

  backend "s3" {
    bucket       = "plumbline-terraform-state"
    key          = "platform/sandbox.tfstate"
    region       = "eu-north-1"
    use_lockfile = true
  }
}

provider "aws" {
  region = "eu-north-1"

  default_tags {
    tags = {
      project     = "platform"
      environment = "sandbox"
    }
  }
}

module "uploads" {
  source = "../../modules/uploads"

  name               = "plumbline-sandbox"
  keep_pictures_days = 14
  web_origin         = "http://localhost:5173"
}

output "queue_arn" {
  value = module.uploads.queue_arn
}
