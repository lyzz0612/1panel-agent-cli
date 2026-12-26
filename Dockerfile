# 1panel-mcp:把面板能力以 MCP over HTTP 暴露出去。
# 镜像内只有一个静态链接的二进制,运行期无 shell、无包管理器。

# syntax=docker/dockerfile:1

FROM rust:1.92-slim-bookworm AS build
WORKDIR /app

# 依赖层单独缓存:先用空壳把依赖编译一遍,再拷真实源码,改代码不会重编依赖。
COPY cli/Cargo.toml cli/Cargo.lock ./cli/
RUN mkdir -p cli/src/bin \
    && printf '' > cli/src/lib.rs \
    && printf 'fn main() {}\n' > cli/src/main.rs \
    && printf 'fn main() {}\n' > cli/src/bin/mcp.rs \
    && cd cli && cargo build --release --locked --bin 1panel-mcp && rm -rf src

# include_str! 会把下面这些文件编进二进制,目录层级必须与仓库一致。
COPY references ./references
COPY SKILL.md commands.md README.md .env.example ./
COPY cli/src ./cli/src
RUN cd cli && cargo build --release --locked --bin 1panel-mcp

FROM gcr.io/distroless/cc-debian12:nonroot

COPY --from=build /app/cli/target/release/1panel-mcp /usr/local/bin/1panel-mcp

ENV MCP_HOST=0.0.0.0 \
    MCP_PORT=8787 \
    PANEL_INSECURE=false

EXPOSE 8787
USER nonroot

ENTRYPOINT ["/usr/local/bin/1panel-mcp"]
