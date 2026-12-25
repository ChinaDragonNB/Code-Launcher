import {
  CirclePlay,
  FolderInput,
  GitBranch,
  Keyboard,
  KeyRound,
  Layers3,
  Rocket,
  Settings2,
  SquareTerminal,
  TextSearch,
  Wrench,
  type LucideIcon,
} from 'lucide-react'
import { t } from './locale'
import { shortcuts } from './shortcuts'

type Topic = {
  id: string
  icon: LucideIcon
  label: string
  title: string
  steps: [heading: string, detail: string, example?: string][]
  tip?: string
}

export function helpTopics(): Topic[] {
  return [
    {
      id: 'start',
      icon: Rocket,
      label: t('快速入门', 'Quick start'),
      title: t('运行第一个服务', 'Run your first service'),
      steps: [
        [
          t('选择项目', 'Choose a project'),
          t(
            '先安装项目需要的运行环境和依赖。按 ⌘O，选择项目根目录，例如包含 package.json 或 pom.xml 的文件夹。',
            'Install the tools and dependencies your project needs. Press ⌘O and choose the project folder, such as the one containing package.json or pom.xml.',
          ),
        ],
        [
          t('导入运行配置', 'Import a run configuration'),
          t(
            '勾选要运行的服务，点击「导入所选」。导入只保存配置，服务会出现在左侧列表中。',
            'Check the services you want and click Import Selected. This saves the configurations and lists the services on the left without starting them.',
          ),
        ],
        [
          t('启动并查看输出', 'Start the service and check its output'),
          t(
            '点击服务右侧的绿色三角，在下方控制台查看启动日志。对于 HTTP 服务，点击表格中的端口号可在浏览器中打开本地地址。',
            'Click the green triangle on the service row. Watch the startup logs in the console below. For an HTTP service, click its port in the table to open it in your browser.',
          ),
        ],
        [
          t('停止服务', 'Stop the service'),
          t(
            '点击红色方块。下次打开应用时，配置会保留，服务需要手动启动。',
            'Click the red square. Your configuration stays saved for the next session. Start the service again when you need it.',
          ),
        ],
      ],
      tip: t(
        '想先试用？如果已安装 Node.js 和 npm，点击欢迎页的「载入示例服务」，运行 picnic-web，再点击端口 15173 打开周末野餐清单。',
        'Have Node.js and npm installed? Click Load Sample Services on the welcome screen, run picnic-web, then click port 15173 to open the picnic checklist.',
      ),
    },
    {
      id: 'workspaces',
      icon: Layers3,
      label: t('工作空间', 'Workspaces'),
      title: t('按环境分开管理服务', 'Separate services by environment'),
      steps: [
        [
          t('新建工作空间', 'Create a workspace'),
          t(
            '点击左上角的工作空间名（初始为 Default），选择「新建工作空间…」并命名，例如「测试环境」。每个空间都有独立的服务列表、参数、环境变量和日志。',
            'Click the workspace name (initially Default), choose New Workspace… and enter a name such as Staging. Each workspace has its own services, arguments, environment variables and logs.',
          ),
        ],
        [
          t('在多个环境使用同一项目', 'Use one project in multiple environments'),
          t(
            '在各空间分别导入同一目录，按需指定不同的环境文件、端口和 SDK。项目源码、默认 SDK、订阅和界面设置共享。同时运行时，两个服务不能占用同一个监听地址和端口。',
            'Import the same folder in each workspace. Choose separate environment files, ports and SDK overrides as needed. Source files, default SDKs, subscription and appearance are shared. For simultaneous runs, use different listening ports.',
          ),
        ],
        [
          t('切换窗口', 'Switch workspaces'),
          t(
            '点击当前空间名，选择目标空间。选择「新窗口」并排使用，或选「当前窗口」切换。原空间的服务会继续运行。已经打开的空间会直接回到前台。',
            'Click the workspace name and choose a destination. Select New Window to use both, or This Window to switch. Services keep running. Selecting an open workspace brings its window forward.',
          ),
        ],
        [
          t('重命名或删除', 'Rename or delete'),
          t(
            '从同一菜单重命名当前空间。删除会清除该空间的服务配置和日志，请先停止其中的服务。项目文件、全局 SDK 和界面设置会保留。',
            'Use the same menu to rename the current workspace. Deleting it removes its configurations and logs. Stop its services first. Project files, global SDKs and appearance settings are kept.',
          ),
        ],
      ],
      tip: t(
        '勾选过「不再询问」？从工作空间菜单选择「切换时重新询问」即可恢复提示。',
        'Selected “Don’t ask again”? Choose Ask Before Switching Again in the workspace menu to restore the prompt.',
      ),
    },
    {
      id: 'orca',
      icon: GitBranch,
      label: 'Worktree',
      title: t('运行工作树中的服务', 'Run services in a Git worktree'),
      steps: [
        [
          t('选择 Worktree 工作空间', 'Select worktree folders'),
          t(
            '点击左侧的分支图标，选择一个或多个存放工作树的文件夹。点击「+」可继续添加。项目按工作空间名分组，点击组名可折叠或展开。启动器每 5 秒刷新一次项目列表。',
            'Click the branch icon and select one or more folders containing your worktrees. Click + to add more. Projects are grouped by workspace name. Click a group to collapse or expand it. The list refreshes every 5 seconds.',
          ),
        ],
        [
          t('查看工作树下的服务', 'Find services under a worktree'),
          t(
            '选择工作树，查看已保存的服务、原仓库的运行配置和工作树根目录的启动入口。启动器不扫描子项目。标有「原仓库」的配置会在当前工作树中运行，仍可指向子目录中的程序。',
            'Select a worktree to see its saved services, run configurations from the original checkout and launch entries at the worktree root. Code Launcher skips nested projects. Configurations marked Original run in the worktree and can target a subdirectory.',
          ),
        ],
        [
          t('编辑或运行', 'Edit or run'),
          t(
            '点击铅笔检查配置。启动器会跳过工作树中缺失的环境文件，不会复制文件。点击绿色三角可保存并运行服务。项目配置有变化时，点击 Worktree 右侧的「重新识别服务」。',
            'Click the pencil to review a configuration. Missing environment files are skipped. No files are copied. Click the green triangle to save and run. Use Rescan Services to check for new configurations.',
          ),
        ],
      ],
      tip: t(
        '在侧栏顶部点击工作空间旁的双向箭头可更换目录，点击「×」可移除。移除后会保留文件和服务配置。已启动的服务会继续运行，可在「运行中」停止。替换同一路径下的工作树后，新工作树不会继承旧配置。',
        'At the top of the sidebar, click the arrows next to a workspace to change its folder or × to remove it. Removing a folder keeps files and configurations intact. Services continue running until you stop them in Running Services. A replacement worktree at the same path starts with its own configurations.',
      ),
    },
    {
      id: 'import',
      icon: FolderInput,
      label: t('导入项目', 'Import projects'),
      title: t('导入已有的运行配置', 'Import existing configurations'),
      steps: [
        [
          t('选择项目目录', 'Select the project folder'),
          t(
            '按 ⌘O 选择项目根目录。使用 IntelliJ IDEA 等 JetBrains IDE 时，也可以直接选择 .idea 或 .run 目录。',
            'Press ⌘O and choose the project root. For IntelliJ IDEA and other JetBrains IDEs, you can also select the .idea or .run folder.',
          ),
        ],
        [
          t('筛选启动入口', 'Find the right entry'),
          t(
            '「IDEA 运行配置」列出 IDE 中保存的启动项。切换到「全部入口」可查看从项目文件中识别出的其他脚本和服务。',
            'IDEA Configurations lists saved run configurations. Switch to All Entries to see additional scripts and services detected in your project files.',
          ),
        ],
        [
          t('核对并导入', 'Review and import'),
          t(
            '核对来源、工作目录和环境文件。勾选需要的配置并点击「导入所选」。如果没有匹配项，点击「手动配置」填写启动参数。',
            'Check the source, working directory and environment files. Select the entries and click Import Selected. If nothing matches, choose Configure Manually.',
          ),
        ],
      ],
      tip: t(
        '导入后两个应用各自保存配置。IDE 中的后续修改不会自动同步到 Code Launcher。',
        'Code Launcher keeps its own copy. Later changes in your IDE do not sync automatically.',
      ),
    },
    {
      id: 'config',
      icon: Settings2,
      label: t('运行配置与 SDK', 'Configuration & SDKs'),
      title: t('配置启动参数和运行环境', 'Set up a runtime and arguments'),
      steps: [
        [
          t('新建或编辑服务', 'Create or edit a service'),
          t(
            '按 ⌘N，选择服务类型并填写名称和工作目录。要修改现有服务，先停止它，再点击该行的 ⋮ → 编辑运行配置。',
            'Press ⌘N, choose a service type and enter its name and working directory. To change an existing service, stop it and select ⋮ → Edit Configuration on its row.',
          ),
        ],
        [
          t('指定启动入口', 'Choose what to run'),
          t(
            '例如，npm 项目选择 package.json 所在目录，再从「脚本」选择 dev。Spring Boot 项目可填写主类、JDK 和「激活的配置」。',
            'For npm, choose the folder containing package.json and select a script such as dev. For Spring Boot, check the main class, JDK and Active profiles.',
          ),
        ],
        [
          t('添加环境变量', 'Set environment variables'),
          t(
            '展开「环境变量与更多选项」，选择 .env 文件或每行输入一个 KEY=value。同名变量以手动输入的值为准。检查命令预览后点击「保存并运行」。',
            'Expand Environment and more options. Choose an .env file or enter one KEY=value per line. Typed values override matching file entries. Review the command and click Save and Run.',
          ),
        ],
      ],
      tip: t(
        '按 ⌘, 打开「设置 → 构建与运行 → SDK 管理」，可为所有服务设置默认工具。单个服务指定的路径优先。',
        'Press ⌘, and open Build & Execution → SDKs to set defaults. A path set for an individual service takes priority.',
      ),
    },
    {
      id: 'custom',
      icon: SquareTerminal,
      label: t('自定义启动', 'Custom commands'),
      title: t('把终端命令保存为服务', 'Save a terminal command as a service'),
      steps: [
        [
          t('命名命令', 'Name your command'),
          t(
            '按 ⇧⌘N 打开「自定义启动」。例如，给前端开发服务起名为「本地前端」。',
            'Press ⇧⌘N to open Custom Command. Give the service a recognizable name, such as Local frontend.',
          ),
        ],
        [
          t('填写命令和工作目录', 'Set the command and working directory'),
          t(
            '如果项目已安装依赖，且 package.json 定义了 dev 脚本，在命令框输入下面这行。展开「工作目录与环境变量」，选择项目目录。',
            'For a project with dependencies installed and a dev script in package.json, enter the command below. Expand Working directory and environment and select the project folder.',
          ),
          'npm run dev',
        ],
        [
          t('保存并运行', 'Save and run'),
          t(
            '按 ⌘↩ 立即运行，或点击「保存」留到以后运行。服务启动后，在控制台查看输出。',
            'Press ⌘↩ to run it now or click Save to run it later. Check the console for output.',
          ),
        ],
      ],
      tip: t(
        '命令由 zsh 执行。让服务在前台运行，避免用 & 放到后台，否则主命令结束时服务也可能停止。',
        'Commands run in zsh. Keep the service in the foreground. A command started with & may stop when the shell exits.',
      ),
    },
    {
      id: 'manage',
      icon: CirclePlay,
      label: t('启停与分组', 'Run and stop services'),
      title: t('同时管理多个服务', 'Manage multiple services'),
      steps: [
        [
          t('找到服务', 'Find a service'),
          t(
            '按 ⌘F 搜索名称、路径或端口。左侧工具栏可按项目分组，或只查看运行中的服务。',
            'Press ⌘F to search by name, path or port. Use the left toolbar to group by project or show only running services.',
          ),
        ],
        [
          t('批量运行或停止', 'Start or stop a selection'),
          t(
            '勾选表格中的多行，点击「运行所选」或「停止所选」。批量运行会同时启动各项，有先后依赖时请分批启动。',
            'Check several rows and click Run Selected or Stop Selected. Services start in parallel. If one depends on another, start them in separate batches.',
          ),
        ],
        [
          t('重启服务', 'Restart services'),
          t(
            '选中一项并按 ⌃R 可运行或重启。要重启整个分组，右键点击左侧分组名称，选择「重启分组」。',
            'Select a service and press ⌃R to start or restart it. To restart a group, right-click its name on the left and choose Restart Group.',
          ),
        ],
      ],
      tip: t(
        '退出应用会停止正在运行的服务。服务长时间没有响应时，先点击「停止」，确认可以中断后再点击「强制停止」。',
        'Quitting stops all running services. If a service is stuck, click Stop first. Use Force Stop only when it is safe to interrupt the process.',
      ),
    },
    {
      id: 'logs',
      icon: TextSearch,
      label: t('日志与端口', 'Logs and ports'),
      title: t('查看日志并打开本地服务', 'Inspect logs and open a local service'),
      steps: [
        [
          t('打开控制台', 'Open the console'),
          t(
            '选中一项服务。若看不到下方面板，按 ⌘4。切换到「运行配置」可核对工作目录、启动命令和退出码。',
            'Select a service. If the lower panel is hidden, press ⌘4. Switch to Configuration to check the working directory, command and exit code.',
          ),
        ],
        [
          t('查看启动信息', 'Check startup details'),
          t(
            '控制台顶部显示已配置的 Spring Profile 和检测到的监听端口。服务输出会保留原有的 ANSI 颜色。如需额外显示每行日志的接收时间，在「设置 → 外观」中开启「显示日志时间」。',
            'The console shows the configured Spring profile and detected ports above the output. It preserves ANSI colors. To add a timestamp for each line, enable Show log timestamps in Settings → Appearance.',
          ),
        ],
        [
          t('筛选和复制日志', 'Filter and copy logs'),
          t(
            '点击控制台的放大镜，输入 ERROR 等关键词。点击「复制日志」会复制筛选结果。清空搜索框可恢复全部日志。',
            'Click the magnifying glass and enter a term such as ERROR. Copy Logs copies the matching lines. Clear the search field to see all lines again.',
          ),
        ],
        [
          t('访问端口', 'Open a port'),
          t(
            '点击 TCP 端口会打开本机 HTTP 地址。带 /udp 的端口仅供查看。后台任务没有监听端口也可以正常运行。',
            'Click a TCP port to open its local HTTP address. Ports marked /udp are for reference. Background tasks can run without listening on a port.',
          ),
        ],
      ],
      tip: t(
        '每个服务最多保留最近 3000 行、2 MiB 日志。退出应用会清空日志，请提前复制需要保留的内容。',
        'Each service retains up to 3,000 recent lines or 2 MiB of output, whichever comes first. Copy any logs you need before quitting.',
      ),
    },
    {
      id: 'trouble',
      icon: Wrench,
      label: t('启动问题', 'Troubleshooting'),
      title: t('服务启动失败怎么办？', 'Why did my service fail to start?'),
      steps: [
        [
          t('找不到命令或 JDK', 'Command or JDK not found'),
          t(
            '确认已安装所需工具。在「设置 → 构建与运行 → SDK 管理」点击「重新检测」。JDK 选择包含 bin/java 的目录，其他工具选择可执行文件。',
            'Check that the tool is installed. In Settings → Build & Execution → SDKs, click Rescan. For a JDK, choose the folder containing bin/java. For other tools, select the executable.',
          ),
        ],
        [
          t('端口被占用', 'Address already in use'),
          t(
            '按 ⌘F 搜索报错中的端口号。若已有服务在使用该端口，确认可以停止后再停止它，或在项目配置中更换端口。',
            'Press ⌘F and search for the port from the error. If another service is using it, stop that service when safe or choose a different port in your project.',
          ),
        ],
        [
          t('进程启动后立即退出', 'Process exits immediately'),
          t(
            '在控制台找到第一条错误，核对工作目录、脚本和 .env 文件。先在同一目录的终端里验证启动命令，再修改配置并重试。',
            'Read the first error in the console. Check the working directory, script and .env files. Try the command in Terminal from the same folder, then update the configuration and run again.',
          ),
        ],
      ],
    },
    {
      id: 'activation',
      icon: KeyRound,
      label: t('激活与订阅', 'Activation & subscription'),
      title: t('激活 Code Launcher', 'Activate Code Launcher'),
      steps: [
        [
          t('输入激活码', 'Enter the activation code'),
          t(
            '首次打开应用，在「管理订阅」窗口输入激活码，按回车或点击「激活」。看到授权信息后，点击「关闭」。激活记录保存在本机，所有工作空间共用，以后启动直接进入主界面。',
            'On first launch, enter your code in Manage Subscriptions and press Return or click Activate. Click Close to continue. All workspaces share the saved activation on this Mac. Future launches open the main window directly.',
          ),
        ],
        [
          t('查看或停用订阅', 'View or deactivate a subscription'),
          t(
            '选择「帮助 → 订阅…」查看授权信息。要停用订阅，先停止所有服务并关闭其他工作空间窗口，再点击「停用订阅」。',
            'Choose Help → Subscription… to see the details. Stop all services and close other workspace windows before clicking Deactivate Subscription.',
          ),
        ],
      ],
      tip: t(
        '停用订阅、丢失激活记录或更换 config.json 中的激活码后，需要重新激活。修改激活码后请重启应用。',
        'Reactivate after deactivating, losing the saved record or changing the code in config.json. Restart the app after changing the code.',
      ),
    },
    {
      id: 'keys',
      icon: Keyboard,
      label: t('快捷键', 'Keyboard shortcuts'),
      title: t('主窗口快捷键', 'Main window shortcuts'),
      steps: shortcuts.map(([zh, en, key]) => [t(zh, en), key]),
    },
  ]
}
