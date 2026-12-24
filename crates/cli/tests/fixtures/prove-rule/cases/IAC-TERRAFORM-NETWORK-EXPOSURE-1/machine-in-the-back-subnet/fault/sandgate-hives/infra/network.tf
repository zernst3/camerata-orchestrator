terraform {
  required_version = ">= 1.15"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.75"
    }
  }

  backend "s3" {
    bucket       = "sandgate-terraform-state"
    key          = "hives/production.tfstate"
    region       = "eu-west-1"
    encrypt      = true
    use_lockfile = true
  }
}

provider "aws" {
  region = "eu-west-1"

  default_tags {
    tags = {
      project     = "hives"
      environment = "production"
    }
  }
}

resource "aws_vpc" "hives" {
  cidr_block           = "10.40.0.0/16"
  enable_dns_hostnames = true

  tags = { Name = "hives" }
}

resource "aws_internet_gateway" "hives" {
  vpc_id = aws_vpc.hives.id
}

# The broker and the dashboard live here and have an address of their own on the internet.
resource "aws_subnet" "front" {
  vpc_id            = aws_vpc.hives.id
  cidr_block        = "10.40.1.0/24"
  availability_zone = "eu-west-1a"

  tags = { Name = "hives-front" }
}

# The records live here. Machines in this subnet reach the internet only through the NAT gateway.
resource "aws_subnet" "back" {
  vpc_id            = aws_vpc.hives.id
  cidr_block        = "10.40.2.0/24"
  availability_zone = "eu-west-1a"

  tags = { Name = "hives-back" }
}

resource "aws_eip" "nat" {
  domain = "vpc"
}

resource "aws_nat_gateway" "back" {
  allocation_id = aws_eip.nat.id
  subnet_id     = aws_subnet.front.id

  depends_on = [aws_internet_gateway.hives]
}

resource "aws_route_table" "front" {
  vpc_id = aws_vpc.hives.id

  route {
    cidr_block = "0.0.0.0/0"
    gateway_id = aws_internet_gateway.hives.id
  }
}

resource "aws_route_table" "back" {
  vpc_id = aws_vpc.hives.id

  route {
    cidr_block     = "0.0.0.0/0"
    nat_gateway_id = aws_nat_gateway.back.id
  }
}

resource "aws_route_table_association" "front" {
  subnet_id      = aws_subnet.front.id
  route_table_id = aws_route_table.front.id
}

resource "aws_route_table_association" "back" {
  subnet_id      = aws_subnet.back.id
  route_table_id = aws_route_table.back.id
}
