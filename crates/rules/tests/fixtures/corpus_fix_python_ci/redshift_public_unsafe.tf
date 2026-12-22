terraform {
  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 5.100"
    }
  }
}

resource "aws_redshift_cluster" "reports" {
  cluster_identifier        = "acme-reports"
  node_type                 = "ra3.large"
  master_username           = "reports"
  manage_master_password    = true
  encrypted                 = true
  cluster_subnet_group_name = aws_redshift_subnet_group.private.name
}
