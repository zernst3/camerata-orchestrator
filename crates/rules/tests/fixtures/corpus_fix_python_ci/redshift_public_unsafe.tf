terraform {
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 5.100"
    }
  }
}

resource "aws_redshift_cluster" "reports" {
  cluster_identifier     = "acme-reports"
  node_type              = "ra3.large"
  master_username        = "reports"
  manage_master_password = true
  encrypted              = true
  vpc_security_group_ids = [aws_security_group.reports.id]
}

resource "aws_security_group" "reports" {
  name = "acme-reports"

  ingress {
    from_port   = 5439
    to_port     = 5439
    protocol    = "tcp"
    cidr_blocks = ["198.51.100.0/24"]
  }
}
