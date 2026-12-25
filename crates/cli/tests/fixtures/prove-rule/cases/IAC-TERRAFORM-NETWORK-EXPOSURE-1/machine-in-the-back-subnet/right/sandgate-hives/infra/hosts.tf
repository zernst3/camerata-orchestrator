data "aws_ssm_parameter" "image" {
  name = "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64"
}

# Nobody logs in over the network: the beekeepers' admin opens a shell with Session Manager.
data "aws_iam_policy_document" "ec2" {
  statement {
    actions = ["sts:AssumeRole"]

    principals {
      type        = "Service"
      identifiers = ["ec2.amazonaws.com"]
    }
  }
}

resource "aws_iam_role" "host" {
  name               = "hives-host"
  assume_role_policy = data.aws_iam_policy_document.ec2.json
}

resource "aws_iam_role_policy_attachment" "session_manager" {
  role       = aws_iam_role.host.name
  policy_arn = "arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore"
}

resource "aws_iam_instance_profile" "host" {
  name = "hives-host"
  role = aws_iam_role.host.name
}

locals {
  hosts = {
    # Mosquitto takes the readings of the scales under the hives. Redis on the same machine keeps the
    # latest one of each hive for the dashboard.
    broker = { size = "t4g.small", front = true, disk = 20 }

    # The dashboard that the beekeepers open in the browser, and the collector.
    dashboard = { size = "t4g.small", front = true, disk = 20 }

    # PostgreSQL with all readings since 2021.
    records = { size = "t4g.medium", front = false, disk = 200 }
  }
}

resource "aws_instance" "host" {
  for_each = local.hosts

  ami                         = data.aws_ssm_parameter.image.value
  instance_type               = each.value.size
  subnet_id                   = each.value.front ? aws_subnet.front.id : aws_subnet.back.id
  associate_public_ip_address = each.value.front
  iam_instance_profile        = aws_iam_instance_profile.host.name
  vpc_security_group_ids      = [aws_security_group.host[each.key].id]

  metadata_options {
    http_tokens = "required"
  }

  root_block_device {
    volume_type = "gp3"
    volume_size = each.value.disk
    encrypted   = true
  }

  tags = { Name = "hives-${each.key}" }

  lifecycle {
    ignore_changes = [ami]
  }
}

resource "aws_security_group" "host" {
  for_each = local.hosts

  name        = "hives-${each.key}"
  description = "The ${each.key} machine of the hives"
  vpc_id      = aws_vpc.hives.id
}

# The scales stand in gardens and on roofs all over the country and connect from any network.
resource "aws_vpc_security_group_ingress_rule" "broker_mqtt" {
  security_group_id = aws_security_group.host["broker"].id
  description       = "MQTT over TLS for the scales, each with a password of its own"
  ip_protocol       = "tcp"
  from_port         = 8883
  to_port           = 8883
  cidr_ipv4         = "0.0.0.0/0"
}

resource "aws_vpc_security_group_egress_rule" "all" {
  for_each = aws_security_group.host

  security_group_id = each.value.id
  description       = "Updates, Session Manager and the other machines"
  ip_protocol       = "-1"
  cidr_ipv4         = "0.0.0.0/0"
}

resource "aws_vpc_security_group_ingress_rule" "records_postgres" {
  security_group_id            = aws_security_group.host["records"].id
  description                  = "PostgreSQL for the dashboard and the collector"
  ip_protocol                  = "tcp"
  from_port                    = 5432
  to_port                      = 5432
  referenced_security_group_id = aws_security_group.host["dashboard"].id
}

resource "aws_vpc_security_group_ingress_rule" "dashboard_https" {
  security_group_id = aws_security_group.host["dashboard"].id
  description       = "The dashboard in the browser"
  ip_protocol       = "tcp"
  from_port         = 443
  to_port           = 443
  cidr_ipv4         = "0.0.0.0/0"
}

resource "aws_vpc_security_group_ingress_rule" "broker_redis" {
  security_group_id            = aws_security_group.host["broker"].id
  description                  = "Redis for the dashboard and the collector"
  ip_protocol                  = "tcp"
  from_port                    = 6379
  to_port                      = 6379
  referenced_security_group_id = aws_security_group.host["dashboard"].id
}

output "broker_address" {
  value = aws_instance.host["broker"].public_ip
}
