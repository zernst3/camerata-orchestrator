terraform {
  required_version = ">= 1.15"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.75"
    }
  }

  backend "s3" {
    bucket       = "northbank-terraform-state"
    key          = "coaches/production.tfstate"
    region       = "eu-west-1"
    encrypt      = true
    use_lockfile = true
  }
}

provider "aws" {
  region = "eu-west-1"

  default_tags {
    tags = {
      project     = "coaches"
      environment = "production"
    }
  }
}

data "aws_vpc" "northbank" {
  tags = { Name = "northbank" }
}

data "aws_subnets" "back" {
  filter {
    name   = "vpc-id"
    values = [data.aws_vpc.northbank.id]
  }

  tags = { tier = "back" }
}

data "aws_security_group" "services" {
  vpc_id = data.aws_vpc.northbank.id
  name   = "coaches-services"
}

data "aws_ssm_parameter" "image" {
  name = "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64"
}

resource "aws_ebs_encryption_by_default" "this" {
  enabled = true
}

resource "aws_db_subnet_group" "back" {
  name       = "coaches"
  subnet_ids = data.aws_subnets.back.ids
}

resource "aws_security_group" "databases" {
  name        = "coaches-databases"
  description = "The databases, for the coaches' own services"
  vpc_id      = data.aws_vpc.northbank.id
}

resource "aws_vpc_security_group_ingress_rule" "databases" {
  security_group_id            = aws_security_group.databases.id
  description                  = "PostgreSQL"
  ip_protocol                  = "tcp"
  from_port                    = 5432
  to_port                      = 5432
  referenced_security_group_id = data.aws_security_group.services.id
}

# The passengers with their names, phone numbers and addresses, and every seat they have booked.
resource "aws_db_instance" "website" {
  identifier                  = "northbank-passengers"
  engine                      = "postgres"
  engine_version              = "17"
  instance_class              = "db.t4g.medium"
  allocated_storage           = 80
  max_allocated_storage       = 300
  storage_type                = "gp3"
  storage_encrypted           = true
  db_name                     = "passengers"
  username                    = "northbank"
  manage_master_user_password = true
  db_subnet_group_name        = aws_db_subnet_group.back.name
  vpc_security_group_ids      = [aws_security_group.databases.id]
  multi_az                    = true
  backup_retention_period     = 21
  backup_window               = "01:30-02:15"
  deletion_protection         = true
  final_snapshot_identifier   = "northbank-passengers-last"

  enabled_cloudwatch_logs_exports = ["postgresql"]
}

# RDS makes no copy of a database whose password it manages itself, so this one is kept by hand.
ephemeral "aws_secretsmanager_secret_version" "rosters" {
  secret_id = "coaches/rosters"
}

# Who drives which coach, with the hours of each driver.
resource "aws_db_instance" "rosters" {
  identifier                = "northbank-rosters"
  engine                    = "postgres"
  engine_version            = "17"
  instance_class            = "db.t4g.small"
  allocated_storage         = 40
  storage_type              = "gp3"
  storage_encrypted         = true
  db_name                   = "rosters"
  username                  = "northbank"
  password_wo               = ephemeral.aws_secretsmanager_secret_version.rosters.secret_string
  password_wo_version       = 1
  db_subnet_group_name      = aws_db_subnet_group.back.name
  vpc_security_group_ids    = [aws_security_group.databases.id]
  backup_retention_period   = 21
  deletion_protection       = true
  final_snapshot_identifier = "northbank-rosters-last"
}

# The screens in the depots read the rosters here.
resource "aws_db_instance" "rosters_screens" {
  identifier             = "northbank-rosters-screens"
  replicate_source_db    = aws_db_instance.rosters.identifier
  instance_class         = "db.t4g.small"
  storage_type           = "gp3"
  vpc_security_group_ids = [aws_security_group.databases.id]
  skip_final_snapshot    = true
}

data "aws_iam_policy_document" "ec2" {
  statement {
    actions = ["sts:AssumeRole"]

    principals {
      type        = "Service"
      identifiers = ["ec2.amazonaws.com"]
    }
  }
}

resource "aws_iam_role" "tracker" {
  name               = "coaches-tracker"
  assume_role_policy = data.aws_iam_policy_document.ec2.json
}

resource "aws_iam_role_policy_attachment" "session_manager" {
  role       = aws_iam_role.tracker.name
  policy_arn = "arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore"
}

resource "aws_iam_instance_profile" "tracker" {
  name = "coaches-tracker"
  role = aws_iam_role.tracker.name
}

data "aws_subnet" "tracker" {
  id = sort(data.aws_subnets.back.ids)[0]
}

# Takes the positions of the coaches and works out how late each of them is.
resource "aws_instance" "tracker" {
  ami                    = data.aws_ssm_parameter.image.value
  instance_type          = "t4g.medium"
  subnet_id              = data.aws_subnet.tracker.id
  iam_instance_profile   = aws_iam_instance_profile.tracker.name
  vpc_security_group_ids = [data.aws_security_group.services.id]

  metadata_options {
    http_tokens = "required"
  }

  tags = { Name = "coaches-tracker" }

  lifecycle {
    ignore_changes = [ami]
  }

  depends_on = [aws_ebs_encryption_by_default.this]
}

resource "aws_ebs_volume" "positions" {
  availability_zone = data.aws_subnet.tracker.availability_zone
  type              = "gp3"
  size              = 200

  tags = { Name = "coaches-positions" }

  depends_on = [aws_ebs_encryption_by_default.this]
}

resource "aws_volume_attachment" "positions" {
  device_name = "/dev/sdf"
  volume_id   = aws_ebs_volume.positions.id
  instance_id = aws_instance.tracker.id
}

output "website_database" {
  value = aws_db_instance.website.address
}
