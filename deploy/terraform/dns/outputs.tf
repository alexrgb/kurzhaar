output "hosts" {
  description = "The six host names of the installation."
  value       = [for h in local.hosts : "${h}.${var.domain}"]
}
