terraform {
  required_version = ">= 1.15"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.75"
    }
  }

  backend "s3" {
    bucket       = "osprey-terraform-state"
    key          = "campsites/production.tfstate"
    region       = "eu-north-1"
    encrypt      = true
    use_lockfile = true
  }
}

provider "aws" {
  region = "eu-north-1"

  default_tags {
    tags = {
      project     = "campsites"
      environment = "production"
    }
  }
}

data "aws_vpc" "osprey" {
  tags = { Name = "osprey" }
}

data "aws_subnets" "data" {
  filter {
    name   = "vpc-id"
    values = [data.aws_vpc.osprey.id]
  }

  tags = { tier = "data" }
}

data "aws_security_group" "website" {
  vpc_id = data.aws_vpc.osprey.id
  name   = "campsites-website"
}

data "aws_security_group" "office" {
  vpc_id = data.aws_vpc.osprey.id
  name   = "campsites-office"
}

resource "aws_db_subnet_group" "data" {
  name       = "campsites"
  subnet_ids = data.aws_subnets.data.ids
}

resource "aws_kms_key" "data" {
  description         = "The databases of the campsites"
  enable_key_rotation = true
}

resource "aws_security_group" "reservations" {
  name        = "campsites-reservations"
  description = "The reservations, for the website and the office"
  vpc_id      = data.aws_vpc.osprey.id
}

resource "aws_vpc_security_group_ingress_rule" "reservations" {
  for_each = {
    website = data.aws_security_group.website.id
    office  = data.aws_security_group.office.id
  }

  security_group_id            = aws_security_group.reservations.id
  description                  = "PostgreSQL for the ${each.key}"
  ip_protocol                  = "tcp"
  from_port                    = 5432
  to_port                      = 5432
  referenced_security_group_id = each.value
}

# Pitches, cabins and who has booked them. The website writes here all day, most of all in spring.
resource "aws_rds_cluster" "reservations" {
  cluster_identifier          = "campsites-reservations"
  engine                      = "aurora-postgresql"
  engine_version              = "17"
  database_name               = "reservations"
  master_username             = "osprey"
  manage_master_user_password = true
  db_subnet_group_name        = aws_db_subnet_group.data.name
  vpc_security_group_ids      = [aws_security_group.reservations.id]
  storage_encrypted           = true
  kms_key_id                  = aws_kms_key.data.arn
  backup_retention_period     = 21
  preferred_backup_window     = "02:00-03:00"
  copy_tags_to_snapshot       = true
  deletion_protection         = true
  final_snapshot_identifier   = "campsites-reservations-last"

  enabled_cloudwatch_logs_exports = ["postgresql"]

  serverlessv2_scaling_configuration {
    min_capacity = 1
    max_capacity = 16
  }
}

resource "aws_rds_cluster_instance" "reservations" {
  for_each = toset(["a", "b"])

  identifier                   = "campsites-reservations-${each.key}"
  cluster_identifier           = aws_rds_cluster.reservations.id
  engine                       = aws_rds_cluster.reservations.engine
  instance_class               = "db.serverless"
  performance_insights_enabled = true
}

resource "aws_security_group" "accounts" {
  name        = "campsites-accounts"
  description = "The bookkeeping, for the office"
  vpc_id      = data.aws_vpc.osprey.id
}

resource "aws_vpc_security_group_ingress_rule" "accounts" {
  security_group_id            = aws_security_group.accounts.id
  description                  = "MariaDB for the office"
  ip_protocol                  = "tcp"
  from_port                    = 3306
  to_port                      = 3306
  referenced_security_group_id = data.aws_security_group.office.id
}

# RDS makes no copy of a database whose password it manages itself, so this one is kept by hand.
ephemeral "aws_secretsmanager_secret_version" "accounts" {
  secret_id = "campsites/accounts"
}

# The bookkeeping package came with MariaDB.
resource "aws_db_instance" "accounts" {
  identifier                = "campsites-accounts"
  engine                    = "mariadb"
  engine_version            = "11.8"
  instance_class            = "db.t4g.medium"
  allocated_storage         = 100
  storage_type              = "gp3"
  db_name                   = "accounts"
  username                  = "osprey"
  password_wo               = ephemeral.aws_secretsmanager_secret_version.accounts.secret_string
  password_wo_version       = 1
  db_subnet_group_name      = aws_db_subnet_group.data.name
  vpc_security_group_ids    = [aws_security_group.accounts.id]
  multi_az                  = true
  storage_encrypted         = true
  kms_key_id                = aws_kms_key.data.arn
  backup_retention_period   = 35
  copy_tags_to_snapshot     = true
  deletion_protection       = true
  final_snapshot_identifier = "campsites-accounts-last"
}

# The long lists for the tax adviser are read from this copy, so the office doesn't wait for them.
resource "aws_db_instance" "accounts_lists" {
  identifier             = "campsites-accounts-lists"
  replicate_source_db    = aws_db_instance.accounts.identifier
  instance_class         = "db.t4g.medium"
  storage_type           = "gp3"
  vpc_security_group_ids = [aws_security_group.accounts.id]
  skip_final_snapshot    = true
}

resource "aws_sns_topic" "duty" {
  name = "campsites-duty"
}

resource "aws_cloudwatch_metric_alarm" "reservations_connections" {
  alarm_name          = "campsites-reservations-connections"
  alarm_description   = "The website keeps too many connections open."
  namespace           = "AWS/RDS"
  metric_name         = "DatabaseConnections"
  dimensions          = { DBClusterIdentifier = aws_rds_cluster.reservations.cluster_identifier }
  statistic           = "Maximum"
  comparison_operator = "GreaterThanThreshold"
  threshold           = 400
  period              = 300
  evaluation_periods  = 3
  alarm_actions       = [aws_sns_topic.duty.arn]
}

output "reservations_address" {
  value = aws_rds_cluster.reservations.endpoint
}

output "reservations_password" {
  description = "The name of the secret, not the password"
  value       = aws_rds_cluster.reservations.master_user_secret[0].secret_arn
}
