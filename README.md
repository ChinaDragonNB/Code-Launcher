# Code Launcher

Code Launcher is a macOS app for managing local services. Import run configurations from JetBrains IDEs or define your own startup commands. From a single window, you can start and stop multiple frontend and backend services at once, check their ports, and view their logs.

![Code Launcher welcome screen with options to import a project, add a service, or run a custom command](snapshot/Snipaste_2026-12-24_15-49-39.png)
![Five sample services grouped by type in the sidebar, with the console below the service list](snapshot/Snipaste_2026-12-24_15-39-01.png)

## Common settings

- **Workspaces.** Click `Default` in the upper-left corner to create separate workspaces for development, testing, or other environments. Each workspace stores its own service configurations. All workspaces share the default SDKs and interface settings.
- **Orca.** Click the branch icon and select your Orca workspace. Code Launcher checks for worktrees every 5 seconds. It lists run configurations from the original checkout and launch entries from each worktree’s root. Configurations can point to subdirectories, but Orca skips nested projects and missing environment files. Click the pencil to edit or the green triangle to save and run. Use **Rescan Services** after changing project settings. Each launcher workspace keeps **Saved Orca Services** separate from **Services**, **Projects**, and their counts. If you replace a worktree at the same path, its old configurations stay in **Saved Orca Services** under **Previous worktree**. You can stop its processes in **Running Services**.
- **Runtime settings.** Choose your default tools under **Settings → Build & Execution → SDKs**. To change the SDK, startup arguments, or environment variables for a single service, stop it first, then choose **⋮ → Edit Configuration…**.
- **Custom commands.** Press ⇧⌘N and enter a run name and a command such as `npm run dev`. Expand **Working directory and environment**, select your project folder, and click **Save and Run**.

For more instructions, choose **Help → Help** from the menu bar.

## Run from source

Install Node.js 22.12 or later, the stable Rust toolchain, and Xcode Command Line Tools. From the project root, run these commands to install dependencies and launch the desktop app.

```sh
npm ci
npm run app
```

## Build and package

### Create a macOS disk image

With the tools listed above installed, run the [packaging script](packaging/build-mac.sh) from the project root. The first build requires an internet connection to download dependencies.

```sh
./packaging/build-mac.sh
```

You can also run `npm run package`. Both commands run the same script, which runs `npm ci`, builds the app for your Mac’s architecture, and verifies the code signature and disk image.

The script saves the disk image in **`packaging/mac/`**. For example, building version 1.0.0 on a Mac with Apple silicon produces `Code Launcher_1.0.0_aarch64.dmg`. Rebuilding replaces the file with the same name and leaves other versions intact. Git ignores both the output directory and the build cache in `packaging/.target/`.

### Build just the app or frontend

Run `npm ci` to install dependencies before using either command.

| Command               | Output                                                    |
| --------------------- | --------------------------------------------------------- |
| `npm run package:app` | `src-tauri/target/release/bundle/macos/Code Launcher.app` |
| `npm run build`       | Static frontend files in `dist/`                          |

## License

Code Launcher’s original code and documentation are licensed under the [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE). Eligible users may use, modify, distribute, and sell the project. The license grants no rights to Anthropic, PBC or the other parties listed in Section 2. If you redistribute the project, you must retain the copyright notice, the permission notice, and the restrictions in Section 2.

The license template comes from [the-shop/mitnc](https://github.com/the-shop/mitnc). Third-party dependencies, fonts, and icons remain subject to their respective licenses. After building, you can find license notices for frontend dependencies and fonts in `dist/licenses/` or in `Contents/Resources/licenses/` inside the app bundle.
