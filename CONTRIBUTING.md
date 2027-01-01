# Contributing to OpenGlance

Thanks for helping improve OpenGlance! Issues, design feedback, documentation updates, and pull requests are welcome.

For code changes, follow the [Engineering Kit](docs/engineering-kit/README.md). Include actual specialist use and check results in the PR, and distinguish deferred native checks from passed automated checks.

## Development workflow

Start with the [roadmap](ROADMAP.md) and [open issues](https://github.com/andrewdeng318/OpenGlance/issues). Every change, including small fixes, design work and documentation, starts with a matching issue. Search existing issues and PRs first. If nothing matches, [open an issue](https://github.com/andrewdeng318/OpenGlance/issues/new/choose) with a fictional example, the desired outcome, acceptance criteria and any data or permission impact. Keep unrelated ideas separate.

### From issue to delivery

- **Before work**, confirm scope and priority on the issue. Maintainers assign a milestone when the work is scheduled. Comment before taking on a task to avoid duplicate work. Maintainers move scoped issues to Ready on the [project board](https://github.com/users/andrewdeng318/projects/5/views/1).
- **During work**, share the branch or draft PR and record blockers on the issue. Move the card to In progress when work starts and In review when the PR is ready. For interface changes, get the mockup approved first. Keep examples public and synthetic.
- **In the PR**, update the matching [roadmap entry](ROADMAP.md) and any affected guide. Record the outcome, remaining limits and evidence link. Link the issue and the updated document. Use `Refs #N` for partial progress. Use `Closes #N` only if a merge into `main` will meet every acceptance criterion.
- **At completion**, update the issue checklist and add a short result with links to the merged PR and current document, checks performed, unverified items and follow-up issues. If a required check is outstanding, leave the issue open. Move the card to Done only when all required checks pass and the issue is resolved. Record local installation and publication only when separately verified.

### Branch and pull request

1. [Fork OpenGlance](https://github.com/andrewdeng318/OpenGlance/fork) on GitHub. Replace `YOUR-USER` below with your GitHub username.
2. Clone your fork and create a branch from the project's latest `main`.

   ```sh
   git clone https://github.com/YOUR-USER/OpenGlance.git
   cd OpenGlance
   git remote add upstream https://github.com/andrewdeng318/OpenGlance.git
   git fetch upstream
   git switch --no-track -c fix/keyboard-focus upstream/main
   ```

3. Make one focused change and run the relevant checks. Push your commits with `git push -u origin HEAD`.
4. [Open a pull request from your fork](https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/working-with-forks/creating-a-pull-request-from-a-fork) into `andrewdeng318/OpenGlance:main`. Use a draft for work in progress. Describe how to verify the change with synthetic examples.
5. Respond to feedback on the same branch. If the base changes and you need to synchronize, run `git fetch upstream` and `git merge upstream/main`. Push the result to the existing PR. After the merge, you can delete your own topic branch.

Maintainers use the same PR process with branches in this repository. See [maintenance and releases](docs/releasing.md) for checks, review and distribution.

## Before Submitting a Pull Request

- Keep changes small, focused, and written in English (code, comments, and docs).
- Read [AGENTS.md](AGENTS.md) for platform scope, UI design gate, and repository rules.
- Never include API keys, local paths, personal hostnames, or real meeting transcripts.
- Use concise Conventional Commit subjects without AI attribution trailers.
- Run the relevant checks for the area you changed and note any untested behavior in the PR description.

## Licensing of Contributions

OpenGlance uses a lightweight **MIT Open-Core** model to maximize adoption while keeping future sustainability options open (such as optional hosted cloud services or commercial editions).

By submitting a pull request or other contribution to this repository, you confirm that:

1. You have the right to submit the contribution.
2. You license the contribution under the project's [MIT License](LICENSE).
3. You grant the project maintainer (`andrewdeng318`) a perpetual, worldwide, non-exclusive, royalty-free, irrevocable license to use, modify, sublicense, and distribute the contribution under the MIT License or alternative commercial/proprietary terms in future official editions or hosted services.

You retain full copyright in your own contributions. This repository does not require signing a separate PDF or external CLA form.

## Trademarks

Contributions and forks remain subject to [TRADEMARKS.md](TRADEMARKS.md).
