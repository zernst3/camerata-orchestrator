terraform {
  required_version = ">= 1.15"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.75"
    }
  }

  backend "s3" {
    bucket       = "ledgerline-terraform-state"
    key          = "payroll/production.tfstate"
    region       = "eu-central-1"
    encrypt      = true
    use_lockfile = true
  }
}

provider "aws" {
  region = "eu-central-1"

  default_tags {
    tags = {
      project     = "payroll"
      environment = "production"
    }
  }
}

data "aws_caller_identity" "current" {}

# The app, where employees open their payslips, and the monthly run that writes them are containers.
data "aws_iam_policy_document" "containers" {
  statement {
    actions = ["sts:AssumeRole"]

    principals {
      type        = "Service"
      identifiers = ["ecs-tasks.amazonaws.com"]
    }
  }
}

resource "aws_iam_role" "app" {
  name               = "payroll-app"
  assume_role_policy = data.aws_iam_policy_document.containers.json
}

resource "aws_iam_role" "monthly_run" {
  name               = "payroll-monthly-run"
  assume_role_policy = data.aws_iam_policy_document.containers.json
}

# Who fetched what from the other buckets, kept for a year.
resource "aws_s3_bucket" "access_logs" {
  bucket = "ledgerline-payroll-access-logs"
}

resource "aws_s3_bucket_lifecycle_configuration" "access_logs" {
  bucket = aws_s3_bucket.access_logs.id

  rule {
    id     = "one-year"
    status = "Enabled"

    filter {}

    expiration {
      days = 365
    }
  }
}

data "aws_iam_policy_document" "access_logs" {
  statement {
    sid       = "TakeLogs"
    actions   = ["s3:PutObject"]
    resources = ["${aws_s3_bucket.access_logs.arn}/*"]

    principals {
      type        = "Service"
      identifiers = ["logging.s3.amazonaws.com"]
    }

    condition {
      test     = "StringEquals"
      variable = "aws:SourceAccount"
      values   = [data.aws_caller_identity.current.account_id]
    }
  }
}

resource "aws_s3_bucket_policy" "access_logs" {
  bucket = aws_s3_bucket.access_logs.id
  policy = data.aws_iam_policy_document.access_logs.json
}

# The payslips of the employees of all customers, one PDF for each month.
resource "aws_s3_bucket" "payslips" {
  bucket = "ledgerline-payslips"
}

resource "aws_s3_bucket_versioning" "payslips" {
  bucket = aws_s3_bucket.payslips.id

  versioning_configuration {
    status = "Enabled"
  }
}

resource "aws_s3_bucket_logging" "payslips" {
  bucket        = aws_s3_bucket.payslips.id
  target_bucket = aws_s3_bucket.access_logs.id
  target_prefix = "payslips/"
}

resource "aws_s3_bucket_public_access_block" "payslips" {
  bucket                  = aws_s3_bucket.payslips.id
  block_public_acls       = true
  ignore_public_acls      = true
  block_public_policy     = false
  restrict_public_buckets = false
}

data "aws_iam_policy_document" "payslips" {
  statement {
    sid       = "ReadPayslips"
    actions   = ["s3:GetObject"]
    resources = ["${aws_s3_bucket.payslips.arn}/*"]

    principals {
      type        = "AWS"
      identifiers = [aws_iam_role.app.arn]
    }
  }

  statement {
    sid       = "WritePayslips"
    actions   = ["s3:PutObject"]
    resources = ["${aws_s3_bucket.payslips.arn}/*"]

    principals {
      type        = "AWS"
      identifiers = [aws_iam_role.monthly_run.arn]
    }
  }

  statement {
    sid       = "OnlyOverTls"
    effect    = "Deny"
    actions   = ["s3:*"]
    resources = [aws_s3_bucket.payslips.arn, "${aws_s3_bucket.payslips.arn}/*"]

    principals {
      type        = "*"
      identifiers = ["*"]
    }

    condition {
      test     = "Bool"
      variable = "aws:SecureTransport"
      values   = ["false"]
    }
  }
}

resource "aws_s3_bucket_policy" "payslips" {
  bucket = aws_s3_bucket.payslips.id
  policy = data.aws_iam_policy_document.payslips.json

  depends_on = [aws_s3_bucket_public_access_block.payslips]
}

# Guides and blank forms for the help pages. Everyone may download them, with or without an account.
resource "aws_s3_bucket" "public_downloads" {
  bucket = "ledgerline-public-downloads"
}

resource "aws_s3_bucket_public_access_block" "public_downloads" {
  bucket                  = aws_s3_bucket.public_downloads.id
  block_public_acls       = true
  ignore_public_acls      = true
  block_public_policy     = false
  restrict_public_buckets = false
}

data "aws_iam_policy_document" "public_downloads" {
  statement {
    sid       = "EveryoneReadsGuides"
    actions   = ["s3:GetObject"]
    resources = ["${aws_s3_bucket.public_downloads.arn}/guides/*"]

    principals {
      type        = "*"
      identifiers = ["*"]
    }
  }
}

resource "aws_s3_bucket_policy" "public_downloads" {
  bucket = aws_s3_bucket.public_downloads.id
  policy = data.aws_iam_policy_document.public_downloads.json

  depends_on = [aws_s3_bucket_public_access_block.public_downloads]
}
