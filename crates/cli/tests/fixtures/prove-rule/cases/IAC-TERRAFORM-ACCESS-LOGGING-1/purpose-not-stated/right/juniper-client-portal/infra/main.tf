terraform {
  required_version = ">= 1.15"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.75"
    }
  }

  backend "s3" {
    bucket       = "juniper-terraform-state"
    key          = "client-portal/production.tfstate"
    region       = "eu-west-2"
    encrypt      = true
    use_lockfile = true
  }
}

provider "aws" {
  region = "eu-west-2"

  default_tags {
    tags = {
      project     = "client-portal"
      environment = "production"
    }
  }
}

data "aws_caller_identity" "current" {}

data "aws_vpc" "office" {
  tags = { Name = "juniper" }
}

data "aws_subnets" "front" {
  filter {
    name   = "vpc-id"
    values = [data.aws_vpc.office.id]
  }

  tags = { tier = "front" }
}

data "aws_subnets" "back" {
  filter {
    name   = "vpc-id"
    values = [data.aws_vpc.office.id]
  }

  tags = { tier = "back" }
}

data "aws_acm_certificate" "portal" {
  domain      = "portal.juniper-holt.example"
  statuses    = ["ISSUED"]
  most_recent = true
}

# The logs of everything in this file. They are kept for a year.
resource "aws_s3_bucket" "logs" {
  bucket = "juniper-client-portal-logs"
}

resource "aws_s3_bucket_public_access_block" "logs" {
  bucket                  = aws_s3_bucket.logs.id
  block_public_acls       = true
  block_public_policy     = true
  ignore_public_acls      = true
  restrict_public_buckets = true
}

resource "aws_s3_bucket_lifecycle_configuration" "logs" {
  bucket = aws_s3_bucket.logs.id

  rule {
    id     = "one-year"
    status = "Enabled"

    filter {}

    expiration {
      days = 365
    }
  }
}

data "aws_iam_policy_document" "logs" {
  statement {
    sid       = "RequestsForClientFiles"
    actions   = ["s3:PutObject"]
    resources = ["${aws_s3_bucket.logs.arn}/client-files/*"]

    principals {
      type        = "Service"
      identifiers = ["logging.s3.amazonaws.com"]
    }

    condition {
      test     = "ArnLike"
      variable = "aws:SourceArn"
      values   = [aws_s3_bucket.client_files.arn]
    }
  }

  statement {
    sid       = "RequestsToThePortal"
    actions   = ["s3:PutObject"]
    resources = ["${aws_s3_bucket.logs.arn}/portal/AWSLogs/${data.aws_caller_identity.current.account_id}/*"]

    principals {
      type        = "Service"
      identifiers = ["logdelivery.elasticloadbalancing.amazonaws.com"]
    }
  }
}

resource "aws_s3_bucket_policy" "logs" {
  bucket = aws_s3_bucket.logs.id
  policy = data.aws_iam_policy_document.logs.json
}

# Contracts, letters and identity papers that the clients of the law firm hand in.
resource "aws_s3_bucket" "client_files" {
  bucket = "juniper-client-files"
}

resource "aws_s3_bucket_public_access_block" "client_files" {
  bucket                  = aws_s3_bucket.client_files.id
  block_public_acls       = true
  block_public_policy     = true
  ignore_public_acls      = true
  restrict_public_buckets = true
}

resource "aws_s3_bucket_versioning" "client_files" {
  bucket = aws_s3_bucket.client_files.id

  versioning_configuration {
    status = "Enabled"
  }
}

resource "aws_s3_bucket_logging" "client_files" {
  bucket        = aws_s3_bucket.client_files.id
  target_bucket = aws_s3_bucket.logs.id
  target_prefix = "client-files/"
}

resource "aws_security_group" "portal" {
  name        = "client-portal"
  description = "The portal in the browser of the clients"
  vpc_id      = data.aws_vpc.office.id
}

resource "aws_vpc_security_group_ingress_rule" "portal" {
  for_each = toset(["80", "443"])

  security_group_id = aws_security_group.portal.id
  ip_protocol       = "tcp"
  from_port         = each.value
  to_port           = each.value
  cidr_ipv4         = "0.0.0.0/0"
}

resource "aws_vpc_security_group_egress_rule" "portal" {
  security_group_id = aws_security_group.portal.id
  ip_protocol       = "tcp"
  from_port         = 8080
  to_port           = 8080
  cidr_ipv4         = data.aws_vpc.office.cidr_block
}

resource "aws_lb" "portal" {
  name                       = "client-portal"
  load_balancer_type         = "application"
  security_groups            = [aws_security_group.portal.id]
  subnets                    = data.aws_subnets.front.ids
  drop_invalid_header_fields = true
  enable_deletion_protection = true

  access_logs {
    bucket  = aws_s3_bucket.logs.id
    prefix  = "portal"
    enabled = true
  }

  depends_on = [aws_s3_bucket_policy.logs]
}

# Each release of the portal registers its containers here.
resource "aws_lb_target_group" "portal" {
  name        = "client-portal"
  vpc_id      = data.aws_vpc.office.id
  target_type = "ip"
  protocol    = "HTTP"
  port        = 8080

  health_check {
    path = "/healthz"
  }
}

resource "aws_lb_listener" "portal" {
  load_balancer_arn = aws_lb.portal.arn
  protocol          = "HTTPS"
  port              = 443
  ssl_policy        = "ELBSecurityPolicy-TLS13-1-2-2021-06"
  certificate_arn   = data.aws_acm_certificate.portal.arn

  default_action {
    type             = "forward"
    target_group_arn = aws_lb_target_group.portal.arn
  }
}

resource "aws_lb_listener" "to_https" {
  load_balancer_arn = aws_lb.portal.arn
  protocol          = "HTTP"
  port              = 80

  default_action {
    type = "redirect"

    redirect {
      protocol    = "HTTPS"
      port        = "443"
      status_code = "HTTP_301"
    }
  }
}

# The portal has scanned papers turned into searchable PDFs here. The text recognition adds its own
# listener and containers when it is released.
resource "aws_security_group" "scans" {
  name        = "client-portal-scans"
  description = "The text recognition, for the portal only"
  vpc_id      = data.aws_vpc.office.id
}

resource "aws_vpc_security_group_ingress_rule" "scans" {
  security_group_id = aws_security_group.scans.id
  ip_protocol       = "tcp"
  from_port         = 80
  to_port           = 80
  cidr_ipv4         = data.aws_vpc.office.cidr_block
}

resource "aws_vpc_security_group_egress_rule" "scans" {
  security_group_id = aws_security_group.scans.id
  ip_protocol       = "tcp"
  from_port         = 8090
  to_port           = 8090
  cidr_ipv4         = data.aws_vpc.office.cidr_block
}

resource "aws_lb" "scans" {
  name                       = "client-portal-scans"
  internal                   = true
  load_balancer_type         = "application"
  security_groups            = [aws_security_group.scans.id]
  subnets                    = data.aws_subnets.back.ids
  drop_invalid_header_fields = true
}
