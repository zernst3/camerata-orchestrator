terraform {
  required_version = ">= 1.15"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.75"
    }
  }

  backend "s3" {
    bucket       = "quillfeather-terraform-state"
    key          = "auctions/production.tfstate"
    region       = "eu-west-2"
    use_lockfile = true
  }
}

provider "aws" {
  region = "eu-west-2"

  default_tags {
    tags = {
      project     = "auctions"
      environment = "production"
    }
  }
}

variable "release" {
  description = "Folder of the bundles in the bucket of the website's builds, such as 2026-11-18.2"
  type        = string
}

locals {
  bundles = "quillfeather-builds"
}

# One item for each lot, with its bids below it. The index holds the lots that are still open, sorted
# by the time at which they end.
resource "aws_dynamodb_table" "lots" {
  name                        = "auctions-lots"
  billing_mode                = "PAY_PER_REQUEST"
  hash_key                    = "lot"
  range_key                   = "entry"
  deletion_protection_enabled = true

  attribute {
    name = "lot"
    type = "S"
  }

  attribute {
    name = "entry"
    type = "S"
  }

  attribute {
    name = "open"
    type = "S"
  }

  attribute {
    name = "ends_at"
    type = "S"
  }

  global_secondary_index {
    name            = "open-lots"
    projection_type = "ALL"
    hash_key        = "open"
    range_key       = "ends_at"
  }

  point_in_time_recovery {
    enabled = true
  }
}

data "aws_iam_policy_document" "function" {
  statement {
    actions = ["sts:AssumeRole"]

    principals {
      type        = "Service"
      identifiers = ["lambda.amazonaws.com"]
    }
  }
}

# Both functions count bids and closed lots. A metric has no address of its own that a policy could
# name, so the namespace is the limit.
data "aws_iam_policy_document" "metrics" {
  statement {
    actions   = ["cloudwatch:PutMetricData"]
    resources = ["*"]

    condition {
      test     = "StringEquals"
      variable = "cloudwatch:namespace"
      values   = ["Auctions"]
    }
  }
}

resource "aws_iam_policy" "metrics" {
  name   = "auctions-metrics"
  policy = data.aws_iam_policy_document.metrics.json
}

# The API: the website shows the lots with it and members place their bids.
resource "aws_iam_role" "api" {
  name               = "auctions-api"
  assume_role_policy = data.aws_iam_policy_document.function.json
}

data "aws_iam_policy_document" "api" {
  statement {
    actions   = ["dynamodb:GetItem", "dynamodb:Query", "dynamodb:PutItem", "dynamodb:UpdateItem"]
    resources = [aws_dynamodb_table.lots.arn, "${aws_dynamodb_table.lots.arn}/index/open-lots"]
  }
}

resource "aws_iam_role_policy" "api" {
  name   = "auctions"
  role   = aws_iam_role.api.id
  policy = data.aws_iam_policy_document.api.json
}

resource "aws_lambda_function" "api" {
  function_name = "auctions-api"
  role          = aws_iam_role.api.arn
  s3_bucket     = local.bundles
  s3_key        = "${var.release}/api.zip"
  handler       = "index.handler"
  runtime       = "nodejs24.x"
  architectures = ["arm64"]
  memory_size   = 512
  timeout       = 10

  environment {
    variables = { LOTS_TABLE = aws_dynamodb_table.lots.name }
  }
}

resource "aws_apigatewayv2_api" "web" {
  name          = "auctions"
  protocol_type = "HTTP"

  cors_configuration {
    allow_origins = ["https://www.quillfeather-auctions.example"]
    allow_methods = ["GET", "POST"]
    allow_headers = ["authorization", "content-type"]
    max_age       = 3600
  }
}

resource "aws_apigatewayv2_integration" "api" {
  api_id                 = aws_apigatewayv2_api.web.id
  integration_type       = "AWS_PROXY"
  integration_uri        = aws_lambda_function.api.invoke_arn
  payload_format_version = "2.0"
}

resource "aws_apigatewayv2_route" "api" {
  api_id    = aws_apigatewayv2_api.web.id
  route_key = "$default"
  target    = "integrations/${aws_apigatewayv2_integration.api.id}"
}

resource "aws_apigatewayv2_stage" "live" {
  api_id      = aws_apigatewayv2_api.web.id
  name        = "$default"
  auto_deploy = true

  default_route_settings {
    throttling_rate_limit  = 200
    throttling_burst_limit = 400
  }
}

resource "aws_lambda_permission" "web" {
  function_name = aws_lambda_function.api.function_name
  action        = "lambda:InvokeFunction"
  principal     = "apigateway.amazonaws.com"
  source_arn    = "${aws_apigatewayv2_api.web.execution_arn}/*/*"
}

# Closes the auctions that have ended and writes down who won. Only the clock below starts it.
resource "aws_iam_role" "closing" {
  name               = "auctions-closing"
  assume_role_policy = data.aws_iam_policy_document.function.json
}

data "aws_iam_policy_document" "closing" {
  statement {
    actions   = ["dynamodb:Query", "dynamodb:UpdateItem"]
    resources = [aws_dynamodb_table.lots.arn, "${aws_dynamodb_table.lots.arn}/index/open-lots"]
  }
}

resource "aws_iam_role_policy" "closing" {
  name   = "auctions"
  role   = aws_iam_role.closing.id
  policy = data.aws_iam_policy_document.closing.json
}

resource "aws_lambda_function" "closing" {
  function_name = "auctions-closing"
  role          = aws_iam_role.closing.arn
  s3_bucket     = local.bundles
  s3_key        = "${var.release}/closing.zip"
  handler       = "index.handler"
  runtime       = "nodejs24.x"
  architectures = ["arm64"]
  memory_size   = 256
  timeout       = 120

  environment {
    variables = { LOTS_TABLE = aws_dynamodb_table.lots.name }
  }
}

resource "aws_cloudwatch_event_rule" "closing" {
  name                = "auctions-closing"
  schedule_expression = "rate(5 minutes)"
}

resource "aws_cloudwatch_event_target" "closing" {
  rule = aws_cloudwatch_event_rule.closing.name
  arn  = aws_lambda_function.closing.arn
}

resource "aws_lambda_permission" "closing" {
  function_name = aws_lambda_function.closing.function_name
  action        = "lambda:InvokeFunction"
  principal     = "events.amazonaws.com"
  source_arn    = aws_cloudwatch_event_rule.closing.arn
}

resource "aws_iam_role_policy_attachment" "metrics" {
  for_each = { api = aws_iam_role.api.name, closing = aws_iam_role.closing.name }

  role       = each.value
  policy_arn = aws_iam_policy.metrics.arn
}

resource "aws_iam_role_policy_attachment" "logs" {
  for_each = { api = aws_iam_role.api.name, closing = aws_iam_role.closing.name }

  role       = each.value
  policy_arn = "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole"
}

# GitHub Actions applies this folder with the role below. It creates roles, functions and tables all
# over the account, so it is an administrator. Only a job in the environment "production" of this one
# repository can take the role.
data "aws_iam_openid_connect_provider" "github" {
  url = "https://token.actions.githubusercontent.com"
}

data "aws_iam_policy_document" "github" {
  statement {
    actions = ["sts:AssumeRoleWithWebIdentity"]

    principals {
      type        = "Federated"
      identifiers = [data.aws_iam_openid_connect_provider.github.arn]
    }

    condition {
      test     = "StringEquals"
      variable = "token.actions.githubusercontent.com:aud"
      values   = ["sts.amazonaws.com"]
    }

    condition {
      test     = "StringEquals"
      variable = "token.actions.githubusercontent.com:sub"
      values   = ["repo:quillfeather/auctions-platform:environment:production"]
    }
  }
}

resource "aws_iam_role" "terraform" {
  name               = "auctions-terraform"
  assume_role_policy = data.aws_iam_policy_document.github.json
}

resource "aws_iam_role_policy_attachment" "terraform" {
  role       = aws_iam_role.terraform.name
  policy_arn = "arn:aws:iam::aws:policy/AdministratorAccess"
}

output "api_address" {
  value = aws_apigatewayv2_stage.live.invoke_url
}
