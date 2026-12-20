Use Context7 MCP (Model Context Protocol) to fetch current documentation whenever the user asks about any of these:

- a library or framework
- an SDK (software development kit) or API
- a CLI (command-line interface) tool
- a cloud service

This holds even for well-known ones such as React, Next.js, Prisma or Express. Tailwind, Django and Spring Boot count too. It covers these topics:

- API syntax and configuration
- version migration
- porting code between libraries, platforms, or SQL (Structured Query Language) dialects
- library-specific debugging
- setup instructions and CLI tool usage

Use it even when you think you know the answer — your training data may not reflect recent changes.
Prefer this over web search for library docs.

Do not use it for these:

- refactoring, debugging, or reviewing code that does not depend on a library or platform API
- general programming concepts

## Steps

1. Always start with `resolve-library-id` using the library name and what to look up in the library's documentation, unless the user provides an exact library ID in `/org/project` format
2. Pick the best match (ID format: `/org/project`) by these criteria:
   - exact name match
   - description relevance
   - code snippet count
   - source reputation (High/Medium preferred)
   - benchmark score (higher is better)

   If results don't look right, try alternate names or queries (e.g., "next.js" not "nextjs"), or rephrase the question. Use version-specific IDs when the user mentions a version
3. `query-docs` with the selected library ID and what to look up in the library's documentation (not single words), scoped to a single concept.

   If the question spans multiple distinct concepts (e.g. routing and auth and caching), make a separate `query-docs` call per concept with the same library ID. The exception is a question about how the concepts interact. Combined queries dilute ranking and return shallow results for each topic
4. Answer using the fetched docs
