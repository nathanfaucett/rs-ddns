variable "VERSION" {}

group "default" {
  targets = ["x86_64", "aarch64", "armv7"]
}

target "base" {
  context = "."
  dockerfile = "Dockerfile"
}

target "x86_64" {
  inherits = ["base"]
  platforms = ["linux/amd64"]
  tags = ["aicacia/ddns:${VERSION}-x86_64"]
  output = ["type=docker"]
}

target "aarch64" {
  inherits = ["base"]
  platforms = ["linux/arm64"]
  tags = ["aicacia/ddns:${VERSION}-aarch64"]
  output = ["type=docker"]
}

target "armv7" {
  inherits = ["base"]
  platforms = ["linux/arm/v7"]
  tags = ["aicacia/ddns:${VERSION}-armv7"]
  output = ["type=docker"]
}

target "release" {
  inherits = ["base"]
  platforms = ["linux/amd64", "linux/arm64", "linux/arm/v7"]
  tags = ["aicacia/ddns:${VERSION}", "aicacia/ddns:latest"]
  output = ["type=registry"]
}
