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
    key          = "platform/production.tfstate"
    region       = "eu-north-1"
    use_lockfile = true
  }
}

provider "aws" {
  region = "eu-north-1"

  default_tags {
    tags = {
      project     = "platform"
      environment = "production"
    }
  }
}

resource "aws_sns_topic" "on_call" {
  name = "plumbline-production-on-call"
}

resource "aws_sns_topic_subscription" "on_call" {
  topic_arn = aws_sns_topic.on_call.arn
  protocol  = "email"
  endpoint  = "on-call@plumbline-coast.example"
}

module "uploads" {
  source = "../../modules/uploads"

  name               = "plumbline-production"
  keep_pictures_days = 730
  web_origin         = "https://app.plumbline-coast.example"
  alarm_topic        = aws_sns_topic.on_call.arn
}

# The worker runs on our own machines with graphics cards and signs in with a certificate of its own.
data "aws_iam_policy_document" "worker_trust" {
  statement {
    actions = ["sts:AssumeRole", "sts:TagSession", "sts:SetSourceIdentity"]

    principals {
      type        = "Service"
      identifiers = ["rolesanywhere.amazonaws.com"]
    }

    condition {
      test     = "ArnEquals"
      variable = "aws:SourceArn"
      values   = ["arn:aws:rolesanywhere:eu-north-1:640217395518:trust-anchor/5d0c1f6e-8a34-4b0e-9c57-2f7be1a9d463"]
    }

    condition {
      test     = "StringEquals"
      variable = "aws:PrincipalTag/x509Subject/CN"
      values   = ["height-map-worker"]
    }
  }
}

data "aws_iam_policy_document" "worker" {
  statement {
    actions   = ["s3:GetObject", "s3:PutObject"]
    resources = ["${module.uploads.bucket_arn}/*"]
  }

  statement {
    actions   = ["sqs:ReceiveMessage", "sqs:DeleteMessage", "sqs:ChangeMessageVisibility"]
    resources = [module.uploads.queue_arn]
  }
}

resource "aws_iam_role" "worker" {
  name               = "plumbline-production-worker"
  assume_role_policy = data.aws_iam_policy_document.worker_trust.json
}

resource "aws_iam_role_policy" "worker" {
  name   = "flights"
  role   = aws_iam_role.worker.id
  policy = data.aws_iam_policy_document.worker.json
}

output "worker_role" {
  value = aws_iam_role.worker.arn
}
