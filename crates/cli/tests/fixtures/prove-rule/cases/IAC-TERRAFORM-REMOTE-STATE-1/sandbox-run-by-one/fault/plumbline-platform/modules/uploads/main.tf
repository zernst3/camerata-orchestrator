terraform {
  required_version = ">= 1.15"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = ">= 6.75"
    }
  }
}

variable "name" {
  description = "Beginning of every name, such as plumbline-production"
  type        = string
}

variable "keep_pictures_days" {
  description = "How long the pictures of a flight stay after the upload"
  type        = number
}

variable "web_origin" {
  description = "Address of the web app that uploads from the browser"
  type        = string
}

variable "alarm_topic" {
  description = "Topic that hears about flights that couldn't be worked on"
  type        = string
  default     = null
}

resource "aws_s3_bucket" "flights" {
  bucket = "${var.name}-flights"
}

resource "aws_s3_bucket_public_access_block" "flights" {
  bucket = aws_s3_bucket.flights.id

  block_public_acls       = true
  block_public_policy     = true
  ignore_public_acls      = true
  restrict_public_buckets = true
}

resource "aws_s3_bucket_cors_configuration" "flights" {
  bucket = aws_s3_bucket.flights.id

  cors_rule {
    allowed_methods = ["PUT"]
    allowed_origins = [var.web_origin]
    allowed_headers = ["content-type"]
    max_age_seconds = 3000
  }
}

resource "aws_s3_bucket_lifecycle_configuration" "flights" {
  bucket = aws_s3_bucket.flights.id

  rule {
    id     = "old-flights"
    status = "Enabled"

    filter {}

    expiration {
      days = var.keep_pictures_days
    }

    abort_incomplete_multipart_upload {
      days_after_initiation = 2
    }
  }
}

resource "aws_sqs_queue" "failed" {
  name                      = "${var.name}-flights-failed"
  message_retention_seconds = 1209600
}

resource "aws_sqs_queue" "flights" {
  name = "${var.name}-flights"

  # A long beach takes the worker up to forty minutes.
  visibility_timeout_seconds = 3600

  redrive_policy = jsonencode({
    deadLetterTargetArn = aws_sqs_queue.failed.arn
    maxReceiveCount     = 3
  })
}

data "aws_iam_policy_document" "flights" {
  statement {
    actions   = ["sqs:SendMessage"]
    resources = [aws_sqs_queue.flights.arn]

    principals {
      type        = "Service"
      identifiers = ["s3.amazonaws.com"]
    }

    condition {
      test     = "ArnEquals"
      variable = "aws:SourceArn"
      values   = [aws_s3_bucket.flights.arn]
    }
  }
}

resource "aws_sqs_queue_policy" "flights" {
  queue_url = aws_sqs_queue.flights.id
  policy    = data.aws_iam_policy_document.flights.json
}

resource "aws_s3_bucket_notification" "flights" {
  bucket = aws_s3_bucket.flights.id

  queue {
    queue_arn     = aws_sqs_queue.flights.arn
    events        = ["s3:ObjectCreated:*"]
    filter_suffix = "flight.json"
  }

  depends_on = [aws_sqs_queue_policy.flights]
}

resource "aws_cloudwatch_metric_alarm" "failed" {
  count = var.alarm_topic == null ? 0 : 1

  alarm_name          = "${var.name}-flights-failed"
  alarm_description   = "A flight couldn't be turned into a height map after three tries."
  namespace           = "AWS/SQS"
  metric_name         = "ApproximateNumberOfMessagesVisible"
  dimensions          = { QueueName = aws_sqs_queue.failed.name }
  statistic           = "Maximum"
  comparison_operator = "GreaterThanThreshold"
  threshold           = 0
  period              = 300
  evaluation_periods  = 1
  alarm_actions       = [var.alarm_topic]
}

output "bucket_arn" {
  value = aws_s3_bucket.flights.arn
}

output "queue_arn" {
  value = aws_sqs_queue.flights.arn
}
