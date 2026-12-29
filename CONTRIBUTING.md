# Contributing to OpenGlance

Thanks for helping improve OpenGlance! Issues, design feedback, documentation updates, and pull requests are welcome.

## Development workflow

Start with the [product backlog](docs/competitive-gaps.md) or an open issue. A small fix can go straight to a pull request. For a larger change, propose the user outcome in an issue first so we can agree on scope and avoid duplicate work.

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
