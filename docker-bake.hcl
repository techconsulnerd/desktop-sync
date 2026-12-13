target "check" {
  context         = "."
  dockerfile      = "docker/Dockerfile"
  target          = "check"
  platforms       = ["linux/amd64"]
  output          = ["type=cacheonly"]
  no-cache-filter = ["check"]
}

target "release" {
  context    = "."
  dockerfile = "docker/Dockerfile"
  target     = "release"
  platforms  = ["linux/amd64"]
  output     = ["type=local,dest=release"]
}

target "dev" {
  context    = "."
  dockerfile = "docker/Dockerfile"
  target     = "dev"
  platforms  = ["linux/amd64"]
  tags       = ["desktop-sync-dev:latest"]
}
