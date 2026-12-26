terraform {
  required_version = ">= 1.15"

  required_providers {
    azurerm = {
      source  = "hashicorp/azurerm"
      version = "~> 5.16"
    }
  }

  backend "azurerm" {
    resource_group_name  = "lanternfish-terraform"
    storage_account_name = "lanternfishstate"
    container_name       = "state"
    key                  = "swim-school.production.tfstate"
    use_azuread_auth     = true
  }
}

provider "azurerm" {
  features {}
}

variable "database_password" {
  description = "The password of the database administrator. The pipeline takes it from the vault."
  type        = string
  sensitive   = true
}

data "azurerm_client_config" "current" {}

locals {
  tags = {
    project     = "swim-school"
    environment = "production"
  }
}

resource "azurerm_resource_group" "school" {
  name     = "lanternfish-swim-school"
  location = "northeurope"
  tags     = local.tags
}

resource "azurerm_virtual_network" "school" {
  name                = "swim-school"
  resource_group_name = azurerm_resource_group.school.name
  location            = azurerm_resource_group.school.location
  address_space       = ["10.60.0.0/16"]
  tags                = local.tags
}

resource "azurerm_subnet" "app" {
  name                 = "app"
  resource_group_name  = azurerm_resource_group.school.name
  virtual_network_name = azurerm_virtual_network.school.name
  address_prefixes     = ["10.60.1.0/26"]

  delegation {
    name = "app-service"

    service_delegation {
      name    = "Microsoft.Web/serverFarms"
      actions = ["Microsoft.Network/virtualNetworks/subnets/action"]
    }
  }
}

# Everything that the app calls sees it under this one address. The text message service asks for it.
resource "azurerm_public_ip" "outgoing" {
  name                = "swim-school-outgoing"
  resource_group_name = azurerm_resource_group.school.name
  location            = azurerm_resource_group.school.location
  allocation_method   = "Static"
  sku                 = "Standard"
  tags                = local.tags
}

resource "azurerm_nat_gateway" "app" {
  name                = "swim-school"
  resource_group_name = azurerm_resource_group.school.name
  location            = azurerm_resource_group.school.location
  sku_name            = "Standard"
  tags                = local.tags
}

resource "azurerm_nat_gateway_public_ip_association" "app" {
  nat_gateway_id       = azurerm_nat_gateway.app.id
  public_ip_address_id = azurerm_public_ip.outgoing.id
}

resource "azurerm_subnet_nat_gateway_association" "app" {
  subnet_id      = azurerm_subnet.app.id
  nat_gateway_id = azurerm_nat_gateway.app.id
}

# Families, their children with date of birth and health remarks, the courses and the payments.
resource "azurerm_postgresql_flexible_server" "school" {
  name                          = "lanternfish-swim-school"
  resource_group_name           = azurerm_resource_group.school.name
  location                      = azurerm_resource_group.school.location
  version                       = "17"
  sku_name                      = "GP_Standard_D2ds_v5"
  storage_mb                    = 65536
  backup_retention_days         = 21
  public_network_access_enabled = true
  administrator_login           = "school"
  administrator_password        = var.database_password
  tags                          = local.tags

  authentication {
    active_directory_auth_enabled = true
    password_auth_enabled         = true
    tenant_id                     = data.azurerm_client_config.current.tenant_id
  }

  lifecycle {
    ignore_changes  = [zone]
    prevent_destroy = true
  }
}

resource "azurerm_postgresql_flexible_server_database" "courses" {
  name      = "courses"
  server_id = azurerm_postgresql_flexible_server.school.id
}

resource "azurerm_postgresql_flexible_server_firewall_rule" "app" {
  name             = "app"
  server_id        = azurerm_postgresql_flexible_server.school.id
  start_ip_address = azurerm_public_ip.outgoing.ip_address
  end_ip_address   = azurerm_public_ip.outgoing.ip_address
}

resource "azurerm_service_plan" "app" {
  name                = "swim-school"
  resource_group_name = azurerm_resource_group.school.name
  location            = azurerm_resource_group.school.location
  os_type             = "Linux"
  sku_name            = "P0v3"
  tags                = local.tags
}

resource "azurerm_linux_web_app" "app" {
  name                      = "lanternfish-swim-school"
  resource_group_name       = azurerm_resource_group.school.name
  location                  = azurerm_resource_group.school.location
  service_plan_id           = azurerm_service_plan.app.id
  virtual_network_subnet_id = azurerm_subnet.app.id
  https_only                = true
  tags                      = local.tags

  identity {
    type = "SystemAssigned"
  }

  site_config {
    vnet_route_all_enabled            = true
    health_check_path                 = "/healthz"
    health_check_eviction_time_in_min = 5
    minimum_tls_version               = "1.2"

    application_stack {
      node_version = "24-lts"
    }
  }

  app_settings = {
    DATABASE_HOST = azurerm_postgresql_flexible_server.school.fqdn
    DATABASE_NAME = azurerm_postgresql_flexible_server_database.courses.name
    DATABASE_USER = "lanternfish-swim-school"
  }
}

# The app signs in to the database with its own identity and needs no password.
resource "azurerm_postgresql_flexible_server_active_directory_administrator" "app" {
  server_name         = azurerm_postgresql_flexible_server.school.name
  resource_group_name = azurerm_resource_group.school.name
  tenant_id           = data.azurerm_client_config.current.tenant_id
  object_id           = azurerm_linux_web_app.app.identity[0].principal_id
  principal_name      = azurerm_linux_web_app.app.name
  principal_type      = "ServicePrincipal"
}

# The accountant's reporting service reads the payments every night. This is its fixed address.
resource "azurerm_postgresql_flexible_server_firewall_rule" "reports" {
  name             = "reports"
  server_id        = azurerm_postgresql_flexible_server.school.id
  start_ip_address = "203.0.113.42"
  end_ip_address   = "203.0.113.42"
}

output "address" {
  value = "https://${azurerm_linux_web_app.app.default_hostname}"
}
