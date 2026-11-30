# BT Market Monitor V1.0
## 技术开发规格书 / Agent 开发交接文档

- **文档版本：** v0.1（需求基线整理稿）
- **整理日期：** 2026-11-30
- **目标平台：** Windows 10 64-bit / Windows 11 64-bit
- **产品形态：** 单机本地 Windows 桌面行情监控器
- **状态：** 核心产品方向、主要交互和技术栈已由产品方确认；数据源和若干工程参数待开发 Agent 调研并向产品方确认
- **主要读者：** 产品 Agent、架构 Agent、前端 Agent、Rust 后端 Agent、数据源 Agent、测试 Agent

> 本文是 V1.0 的工程交接基线，不代表所有行情数据源已经接通，也不代表所有品种都已验证能获得免费、实时、可商用或可持续的数据。开发 Agent 必须先验证数据来源、刷新频率、延迟、服务条款和数据口径，不得用模拟值冒充真实行情。

---

# 0. Agent 执行规则

1. **先读本文件，再开始编码。** 本文件的“已确认”事项不得自行改动。
2. **标记含义：**
   - `[CONFIRMED]`：产品方已确认，V1.0 必须按此实现。
   - `[PROPOSED]`：工程建议，可作为默认设计；如会改变用户体验、成本或数据含义，须向产品方确认。
   - `[OPEN]`：尚未决定，负责该模块的 Agent 必须先调研，再向产品方提问，不得擅自定案。
   - `[OUT-OF-SCOPE]`：不属于 V1.0。
3. **数据真实性优先于覆盖率。** 某品种没有可验证的免费数据源时，应显示“暂不可用/无合规免费来源”，不得生成假价格、伪实时价格或拼接不兼容报价。
4. **不得绕过数据源限制。** 不得绕过登录、验证码、反爬、付费墙或服务条款限制；不得把“网页能看到”理解为允许程序化抓取。必须记录来源、条款、归属、限频和延迟信息。
5. **不得把采集频率等同于行情实时性。** 5–10 秒是应用侧的目标轮询/检查区间，不是交易所或数据提供方的报价更新承诺。每个 Adapter 必须遵守自身的最小请求间隔和来源限频。
6. **保持前后端边界。** React 前端不得直接请求行情源、直接写 SQLite 或实现价格预警业务规则。行情、存储、预警和系统集成统一由 Rust 后端负责。
7. **任何技术栈替换、数据库结构重大变更、接口破坏性变更，必须先提交 ADR（Architecture Decision Record）。**
8. **所有无法在当前阶段解决的选择统一进入第 18 节“待确认清单”。** Agent 可以按本文件已明确部分继续推进，不要为非阻断问题停工。

# 1. 产品定义与目标

## 1.1 产品定义

BT Market Monitor 是一款常驻 Windows 桌面的多品种行情监控器。用户通过三种窗口形态查看自选市场价格曲线和涨跌信息；程序在本机调度免费行情来源，保存本地历史数据，执行价格预警，并提供备份及 Excel/CSV 导出。

## 1.2 核心目标

- 在桌面上提供可收缩、可展开、可查看详情的行情悬浮窗口。
- 覆盖贵金属、国内黄金、国内工业金属现货、国际原油期货、人民币汇率和塑料原材料六大类别。
- 首版数据接口预算为 **0 元**；不得把付费行情接口作为 V1.0 的运行前提。
- 应用目标检查/刷新间隔为 **5–10 秒**；实际刷新受各来源频率、市场开放状态和数据发布时间限制。
- 将行情、设置、预警、历史记录保存在本机，不依赖云端账户或自建服务器。
- 通过数据源注册表和 Adapter 解耦行情来源，便于未来替换数据源。
- 不隐瞒数据延迟、陈旧、来源切换和数据缺口。

## 1.3 V1.0 非目标

- `[OUT-OF-SCOPE]` 下单、交易执行、券商/交易所账户连接。
- `[OUT-OF-SCOPE]` 投资建议、自动买卖信号、收益承诺。
- `[OUT-OF-SCOPE]` 云同步、多设备实时共享、用户账号体系、远程服务器。
- `[OUT-OF-SCOPE]` 付费行情接口、付费 API 订阅。
- `[OUT-OF-SCOPE]` 将现货报价、期货报价、结算价、银行牌价和中间价混为同一序列。
- `[OUT-OF-SCOPE]` 把所有品种都承诺为 5–10 秒实时更新。

# 2. 已确认的产品需求基线

## 2.1 平台与部署

| 项目 | 要求 | 状态 |
|---|---|---|
| 操作系统 | Windows 10 64-bit（测试基线建议 22H2）和 Windows 11 64-bit | CONFIRMED |
| Windows 32-bit | 不支持 | CONFIRMED |
| Windows ARM | V1.0 暂不支持 | PROPOSED，发布前复核 |
| 部署 | 单机本地运行 | CONFIRMED |
| 云服务器 | 不需要 | CONFIRMED |
| 用户账号 | 不需要 | CONFIRMED |
| 数据库 | 本地 SQLite | CONFIRMED |
| 单实例 | 同一用户会话只允许一个应用实例 | CONFIRMED |
| 安装包 | Windows 安装程序；优先 NSIS `.exe`，可同时产出 `.msi` | `.exe` 优先为 PROPOSED；安装包格式由 Agent 验证 |
| 开机启动 | 设置页面提供开关 | CONFIRMED；首次默认值 OPEN |
| 关闭按钮 | 直接退出整个程序，停止采集任务 | CONFIRMED |

## 2.2 技术栈

**[CONFIRMED] 核心技术栈：**

| 层 | 技术 |
|---|---|
| 桌面应用框架 | Tauri 2 |
| 前端 | React + TypeScript |
| 前端构建 | Vite |
| 后端 | Rust |
| 异步运行时 | Tokio |
| HTTP 客户端 | Reqwest |
| 本地数据库 | SQLite |
| 图表 | Apache ECharts |
| 序列化 | Serde / serde_json |

**工程建议：**

- Rust 工具链最低版本按所采用的 Tauri 官方插件要求锁定；当前官方 Autostart、Global Shortcut、Notification、Single Instance 插件文档标示最低 Rust 版本为 1.90。项目初始化时重新核对并锁定兼容版本。
- 使用 `Cargo.lock` 和前端 lockfile 固定依赖树；禁止使用未锁定的 `*` 版本。
- 数据库访问集中在 Rust Repository 层；前端不得直接调用 SQLite。
- 价格运算使用十进制定点类型（如 `rust_decimal`），避免用二进制浮点数进行财务/报价精度计算。
- SQLite 金额字段可使用规范化十进制字符串存储；所有展示精度由品种配置控制。

## 2.3 六大行情分类与品种范围

下表定义 V1.0 的目标品种范围。**它是产品范围，不代表每个品种已有合格免费数据源。** 所有品种必须经数据源验证后才能标记为可采集。

| 分类 ID | 分类 | V1.0 目标品种 | 报价口径 / 单位 |
|---|---|---|---|
| `precious_metals` | 贵金属 | 国际现货黄金 XAU/USD；国际现货白银 XAG/USD | USD/金衡盎司；现货报价 |
| `china_gold` | 国内黄金 | 上海黄金交易所 Au99.99；Au(T+D) | 建议 CNY/克；需验证源字段及交易所合约口径 |
| `industrial_metals` | 工业金属 | 铜、铝、锌 | 国内现货；上海/华东报价 + 全国均价；建议 CNY/吨 |
| `energy` | 能源 | WTI、Brent | 近月连续期货价格；USD/桶 |
| `fx` | 外汇 | USD/CNY 在岸；USD/CNH 离岸 | 人民币/美元；建议显示 4 位小数 |
| `plastic_resins` | 塑料原材料 | PVC、PP、PE、ABS、PS、PET、PC | 国内原材料市场报价；建议 CNY/吨，按牌号、地区、报价类型拆分 |

### 2.3.1 工业金属拆分

每一种金属至少应能够建立两条独立报价序列：

- 上海/华东现货报价；
- 全国现货均价。

两条序列必须使用独立的 `instrument_id` 或独立的 `quote_variant`，不能将二者平均、拼接或覆盖。铜、铝、锌分别处理。报价需记录品级、地区、报价类型、来源和报价日期。

### 2.3.2 塑料原材料拆分

目标品种：

- PVC：重点关注 SG-5 树脂粉；区分电石法/乙烯法（若来源提供）。
- PP：牌号/用途待确认，如拉丝、注塑等。
- PE：HDPE、LDPE、LLDPE 分开建品种，不可合并成一条价格线。
- ABS：通用注塑级等具体牌号待确认。
- PS：GPPS、HIPS 分开建品种。
- PET：具体产品/牌号口径待确认。
- PC：通用注塑级等具体牌号待确认。

默认只监控塑料**原材料**，不把 PVC 管材、薄膜、板材、塑料制品等成品价格放入 V1.0 原料分类。

### 2.3.3 原油连续合约

WTI 与 Brent 使用近月连续期货行情。连续合约换月规则（按成交量、持仓量、固定换月日或来源自带连续合约）属于 `[OPEN]`。历史图必须标识换月处理方式；不得让合约切换造成的价差被误认为市场瞬间涨跌。

### 2.3.4 USD/CNY 与 USD/CNH

- 同时监控在岸 USD/CNY 和离岸 USD/CNH。
- 两条序列独立保存、独立绘图、独立预警。
- **V1.0 阶段 B：** 两条汇率曲线 + 当前价差 + 历史价差曲线。
- **后续阶段 C：** 增加历史最大/最小价差、价差统计、价差预警。
- 价差公式：`USD/CNH - USD/CNY`。
- 只有两条报价的市场时间差在允许范围内时，才显示为“同步价差”；否则显示“时间不同步/仅供参考”，不得把不同时间报价伪装成实时价差。
- 在岸/离岸交易时段和数据源可能不同，价差序列必须保存两侧原始报价时间。

## 2.4 三种窗口形态

用户指定的状态映射必须保持一致：

| 形态代码 | 名称 | 核心用途 |
|---|---|---|
| A | 收缩模式 | 桌面占用最小的行情速览 |
| D | 展开模式 | 半透明/毛玻璃悬浮行情面板 |
| B | 详情模式 | 完整行情图表和行情信息 |

### A：收缩模式

- 显示用户自选品种，而非强制显示全部品种。
- 每行至少包含品种名称、最新可用价格、涨跌额/幅（数据可用时）、迷你走势和数据状态。
- 支持滚动或有限行显示；具体默认高度/显示行数为 `[OPEN]`。
- 该模式采用简化周期：分时、5 分钟、1 小时、日线、周线。
- 点击品种可进入对应详情（交互路径由 UI Agent 提案）。

### D：展开模式

- 透明悬浮窗，支持拖动、调整尺寸、手动置顶。
- 使用 Windows 原生毛玻璃/亚克力效果（Frosted Glass / Acrylic）；不是普通无模糊透明背景。
- 背景不透明度可调，范围 40%–100%，建议默认 85%。这里的“85%”指背景层不透明度；数值越低，桌面透出越多。
- 透明度只影响背景/装饰层，前景文字、价格、图标、曲线保持清晰不透明。
- 鼠标穿透独立控制，不与透明度绑定。
- 如果原生毛玻璃效果不可用或性能不合格，采用半透明背景作为兼容降级，并显示兼容状态；不得把降级描述为原生毛玻璃。
- Windows 10 与 Windows 11 的 Acrylic 表现必须分别测试。

### B：详情模式

- 展示主图、当前价格、涨跌额/幅、报价来源、市场时间、采集时间、数据状态、品种信息和自选列表。
- 完整周期：分时、1 分钟、5 分钟、15 分钟、1 小时、日线、周线、月线。
- 允许切换品种、图表周期；图表时间范围必须匹配实际可用历史数据。
- 若历史数据不足，显示数据起始时间及缺失区间，不得补造 K 线。

### 三态共同规则

- 三态由用户点击切换；不采用鼠标悬停自动展开作为默认交互。
- 行情采集不因窗口形态变化而重启或中断。
- 保存窗口位置、尺寸、上次形态；多显示器情况下恢复时若原显示器不存在，回退到主显示器可见区域。
- 允许手动开启/关闭置顶。
- 点击关闭按钮直接退出应用，不是隐藏到系统托盘。

## 2.5 窗口快捷键与鼠标穿透

| 功能 | 默认快捷键 | 行为 |
|---|---|---|
| 显示/隐藏窗口 | `Ctrl + Shift + G` | 显示与隐藏切换；显示时恢复上次形态/位置 |
| 鼠标穿透 | `Ctrl + Shift + P` | 开启/关闭鼠标穿透 |

规则：

- 两个快捷键都支持用户自定义。
- 注册前检测与本程序其他快捷键冲突；若系统或其他程序占用，提示用户换键。
- 穿透开启后，窗口不能接收鼠标点击；必须能通过全局快捷键关闭穿透。
- 穿透状态在程序重启后默认关闭，防止窗口无法操作。
- 程序退出时注销所有全局快捷键。
- 全局快捷键仅在本程序运行时生效。

## 2.6 主题与视觉

- `[CONFIRMED]` 主题跟随 Windows 系统主题（System Theme）：系统为浅色则应用浅色，系统为深色则应用深色。
- 系统主题变更时，应用应同步更新；若系统通知无法触发主题变化，至少在窗口重新激活时重新检测。
- D 模式毛玻璃背景的色调随系统主题切换。
- 价格涨跌颜色的最终区域习惯/配色需由 UI Agent 设计并在待确认清单中确认；不能仅凭国际市场常见“绿涨红跌”推定用户偏好。

## 2.7 自选与分类管理

- 同时支持 **自选列表 + 分类分组管理（B+C）**。
- 自选列表决定 A 收缩模式展示哪些品种；分类页面用于查看/管理全部监控品种。
- 自选与后台采集相互独立：取消自选不停止采集；收藏某品种也不自动开启其分类（若分类/品种关闭则仍不采集）。
- 支持添加、移除自选、排序、分类查看、品种搜索、重点品种标记。
- 具体是否允许用户自建自定义分类为 `[OPEN]`；V1.0 至少支持六个预置分类。

## 2.8 分类启用与品种独立开关

采用 **分类启用 + 品种独立开关**：

1. 首次启动展示分类选择页，用户选择要监控的分类。
2. 用户选择并启用某分类时，该分类下已配置的品种默认开启采集。
3. 分类启用后，用户可单独暂停其中某个品种。
4. 分类关闭时，该分类所有采集请求停止。
5. 再次开启分类时恢复该分类及品种原有启用状态，不应覆盖用户之前单独暂停的品种设置。
6. 新增品种默认启用，但允许立即单独暂停。
7. 关闭分类、暂停品种都不得删除历史数据或预警规则。
8. 删除自选不改变采集状态。
9. 删除品种配置必须二次确认；优先采用软删除/停用，不直接级联删除历史行情。
10. 程序退出后停止全部采集任务；下次启动恢复配置。

首次启动分类选择页必须允许用户选择多个分类；建议不默认勾选全部分类。用户至少选择一个分类后继续；是否允许“暂不选择、稍后再配置”由 UI Agent 在第 18 节确认。

## 2.9 行情采集频率与免费限制

- `[CONFIRMED]` 接口预算：0 元；V1.0 不得依赖付费行情 API。
- `[CONFIRMED]` 目标检查间隔：5–10 秒。
- `[PROPOSED]` 调度器默认目标轮询周期可以设为 10 秒；最终数值需根据数据源限频验证，并允许每个 Adapter 配置最小间隔。
- 不同来源采用独立调度，不要求所有品种同秒请求。
- 如果数据源本身每分钟/每日发布一次报价，则按来源规则获取；不重复请求或伪造 5 秒的新报价。
- 同一来源请求必须支持限流、超时、指数退避、抖动、熔断/暂停和恢复。
- 相同时间戳、相同来源、相同价格的数据需要去重；无变化报价不应重复写满历史库。
- 网络断开时保留最后有效报价，并明确显示陈旧/连接失败。

## 2.10 数据状态与真实性

每个报价至少应具有以下状态之一：

- `REALTIME`：来源明确声明为实时且已验证。
- `DELAYED`：来源明确为延迟行情，需显示延迟信息（若可获得）。
- `UPDATED_UNVERIFIED`：成功获取新数据，但实时性/延迟无法被来源证明。
- `STALE`：超过该来源/品种定义的有效时间。
- `ERROR`：请求或解析失败。
- `MARKET_CLOSED`：市场休市/非报价时段；保留最后报价，不自动标成实时。
- `UNAVAILABLE`：无可用免费来源或未完成配置。

陈旧阈值不得统一硬编码为 10 秒。数据源 Adapter 必须提供 `freshness_ttl_seconds` 或适用的更新周期策略；低频现货/日度市场应采用符合其发布周期的判断规则。

展示至少包括：价格、单位、币种、来源、市场报价时间、应用获取时间、状态和延迟标签（可获得时）。

# 3. 行情数据源与 Adapter 架构

## 3.1 总原则

采用 Data Source Registry + 独立 Adapter。不得把数据源 URL、解析逻辑、频率限制和品种映射散落在 UI 或单一大函数中。

## 3.2 数据源注册表字段

每个数据源至少登记：

- `source_id`、名称、所属机构/网站、来源类型（官方/公开网页/公共接口/其他）。
- 官方文档 URL、数据 URL、条款 URL、归属/署名要求。
- 免费/付费状态；V1.0 仅允许免费来源。
- 是否需要 API Key；如果要免费注册 Key，必须在确认清单中说明。
- 覆盖市场、品种、地区和品级。
- 报价类型：现货/期货/汇率/中间价/结算价等。
- 时间戳时区、单位、币种、报价精度。
- 数据延迟说明、最小请求间隔、速率限制、每日配额。
- 是否允许自动化请求、本地缓存/历史保存的条款说明。
- 最近验证时间、验证环境、HTTP 状态、解析成功率、最后成功时间。
- 运行状态：`UNVERIFIED`、`ACTIVE`、`DEGRADED`、`DISABLED`。

## 3.3 来源准入门槛

数据源只有通过以下验证才能进入 `ACTIVE`：

1. 能说明来源和数据口径；
2. 确认为免费，不要求付费订阅；
3. 确认程序化访问方式及服务条款允许的范围；
4. 实际抓取/请求成功，解析字段稳定；
5. 可识别市场时间与采集时间；
6. 可给出延迟/更新频率或明确标为未知；
7. 在低频或限频要求下可稳定运行；
8. 数据单位和品种口径可以标准化。

不能满足时标记为 `UNVERIFIED` 或 `UNAVAILABLE`，不允许显示成实时行情。

## 3.4 Adapter 接口建议

```rust
#[async_trait::async_trait]
pub trait MarketDataAdapter: Send + Sync {
    fn source_id(&self) -> &'static str;
    fn capabilities(&self) -> AdapterCapabilities;
    async fn health_check(&self) -> Result<SourceHealth, AdapterError>;
    async fn fetch_quotes(
        &self,
        instruments: &[InstrumentRequest],
    ) -> Result<Vec<NormalizedQuote>, AdapterError>;
}

pub struct AdapterCapabilities {
    pub min_poll_interval_secs: u64,
    pub freshness_ttl_secs: Option<u64>,
    pub supports_historical: bool,
    pub supports_intraday: bool,
    pub supports_previous_close: bool,
    pub requires_api_key: bool,
    pub declared_delay_secs: Option<u64>,
}
```

接口可以按真实来源能力调整，但必须保留：来源信息、限频、更新时间、延迟声明、错误分类和品种映射。

## 3.5 备用来源策略

- 只有相同市场、相同品级、相同报价类型、单位和币种兼容时，才允许自动切换备用来源。
- 切换来源时，UI 必须显示当前来源变化。
- 来源不兼容时不能直接续接同一条曲线；应分开显示或建立独立序列。
- 不允许跨来源简单取平均，除非产品方明确要求并确认计算口径。

# 4. 统一行情模型与计算

## 4.1 标准化报价字段

`NormalizedQuote` 至少包括：

- instrument_id
- source_id
- source_symbol
- market_time（UTC 毫秒）
- fetched_at（UTC 毫秒）
- price（十进制字符串）
- currency
- unit
- quote_type
- region / grade（适用时）
- bid / ask / volume（来源提供时）
- declared_delay_seconds（可为空）
- data_status
- raw_hash（用于去重）
- raw_payload（可选，注意存储及隐私/条款要求）

## 4.2 涨跌额和涨跌幅

默认参考价格为上一交易日收盘价。每个品种必须使用对应市场日历和正确的参考口径。

- 计算涨跌额：当前价格 - 上一交易日收盘参考价。
- 计算涨跌幅：涨跌额 / 上一交易日收盘参考价 × 100%。
- 如果来源只提供结算价，必须显示“结算价参考”，不得标成收盘价。
- 如果某品种没有可验证的上一交易日收盘价，则涨跌额/涨跌幅显示“暂无基准”，不得用前一条采集值冒充上一交易日收盘价。
- 对低频现货/塑料报价，若供应商只提供日度评估价，必须标注报价类型和日期；不得套用交易所日内收盘语义。

## 4.3 USD/CNY 与 USD/CNH 价差

`spread = usd_cnh_price - usd_cny_price`。

计算必须校验两条报价的市场时间差；超出产品方确认的同步窗口时，将状态标为 `UNSYNCED`，只允许展示两边报价，不允许展示“实时价差”。同步窗口为 `[OPEN]`。

# 5. 图表与历史数据

## 5.1 时间周期

| 页面 | 周期 |
|---|---|
| A 收缩模式 | 分时、5 分钟、1 小时、日线、周线 |
| B 详情模式 | 分时、1 分钟、5 分钟、15 分钟、1 小时、日线、周线、月线 |

D 展开模式展示简化行情信息，具体是否提供小图周期切换由 UI Agent 提案并确认。

## 5.2 K 线生成规则

- 来源提供真实历史 K 线时，保留来源类型和来源时间戳。
- 来源只提供快照报价时，应用可将已采集报价聚合为“本地采集 K 线/观察曲线”，必须标注为本地生成，不得伪装成交易所成交 K 线。
- OHLC 聚合按市场时区和交易时段执行；休市期间不得自动补零或生成虚构价格。
- 数据缺口必须保留，不要用上一根 K 线填充并伪装成新数据。
- 无法获取历史回补时，从软件开始采集之时逐步积累。

## 5.3 历史保存期限

- `[CONFIRMED]` 每个品种可独立设置保存期限。
- 设置选项建议：7 天、30 天、90 天、180 天、1 年、3 年、永久保存；允许未来扩展自定义天数。
- `[OPEN]` 每个品种的默认保存期限未确定。
- 实施建议：未设置期限时暂不自动清理，界面提示“尚未配置自动清理期限”；用户设置后才按品种运行清理任务。此默认行为须在首次历史数据设置中确认。
- 清理时按 instrument_id 独立执行；不得误删其他品种记录。
- 若删除原始采样但保留聚合 K 线，必须明确记录数据层级和保留规则。

# 6. 价格预警引擎

## 6.1 预警类型

- 价格达到指定值：高于/低于某价格。
- 涨跌金额：较参考价格上涨/下跌指定金额。
- 涨跌百分比：较上一交易日收盘参考价格上涨/下跌指定百分比。

每条规则绑定一个 instrument_id。不同品种独立设置阈值、启用状态和触发状态。

## 6.2 参考基准

涨跌金额/涨跌幅默认使用上一交易日收盘价。市场日历必须按品种配置。来源只有结算价时，按结算价展示并记录参考类型。

## 6.3 单次触发与重新布防

采用“条件第一次成立触发一次；条件恢复正常后重新布防”的状态机。

- 对“低于阈值”规则：首次从阈值上方进入阈值下方时触发；价格恢复到阈值及以上时重新布防。
- 对“高于阈值”规则：首次从阈值下方进入阈值上方时触发；价格恢复到阈值及以下时重新布防。
- 涨跌幅规则在其条件为 false 后重新布防。
- 同一规则已触发且条件持续成立时，不重复通知。
- 规则触发仅基于新鲜、有效、可用于比较的报价；`STALE`、`ERROR`、`UNAVAILABLE` 不触发新预警。
- 来源切换、市场时间重置、无基准价时，需重新验证规则状态，防止错误触发。

## 6.4 通知

- `[CONFIRMED]` 只采用 Windows 系统通知作为主要预警方式，不把应用内弹窗作为主要通知。
- 通知内容：品种名称、触发价格、触发规则、报价时间、报价来源。
- 通知权限/系统勿扰/Windows 通知关闭时，应用需在通知设置页显示可能无法送达的状态。
- Tauri 官方 Notification 插件在 Windows 上需要安装后的应用才能按预期显示通知；开发态显示不能替代正式安装包验收。

# 7. 本地数据库设计

## 7.1 设计原则

- SQLite 单机数据库，建议启用 WAL、外键、合理 busy_timeout。
- 数据库访问统一在 Rust Repository 层。
- 价格以十进制文本保存；不使用 REAL 做精确价格计算。
- 使用 UTC 毫秒时间戳；界面展示按市场时区转换。
- 主要业务表使用软删除或状态字段，避免用户移除品种时误删历史数据。
- 数据库 migration 必须可重复验证，版本号纳入 `schema_migrations`。

## 7.2 核心表

- `categories`：六大预设类别与启用状态。
- `instruments`：品种主数据、单位、币种、市场、品级。
- `instrument_settings`：单品种采集开关、历史保留期限和展示设置。
- `data_sources`：数据源注册表。
- `instrument_source_bindings`：品种与来源的映射及优先级。
- `quotes`：标准化报价历史。
- `price_bars`：来源 K 线或本地聚合 K 线。
- `reference_prices`：上一交易日收盘/结算参考价。
- `watchlists`、`watchlist_items`：自选列表及排序。
- `alert_rules`、`alert_events`：预警规则及历史事件。
- `collector_runs`：采集运行与错误记录。
- `backup_history`：备份记录。
- `app_settings`：窗口、主题、快捷键、启动等设置。

## 7.3 初始 Migration

详细 SQL 单独交付在交接包根目录的 `0001_initial_schema.sql`；集成到项目后应放入 `src-tauri/migrations/0001_initial_schema.sql`。Agent 必须按本文第 7 节模型继续审查字段，并通过实际 SQLite migration 测试。

# 8. 前后端接口规范

## 8.1 交互原则

- 前端通过 Tauri `invoke` 调用 Commands。
- 后端通过 Tauri `emit` 推送行情、采集状态、系统状态和预警事件。
- Command 返回统一 `Result<T, AppError>`；错误必须带稳定错误码和用户可读消息。
- UI 不应每 5 秒全量拉取数据库；后端推送有变化的报价，前端按 instrument_id 更新。

## 8.2 建议 Commands

### 初始化与设置

- `get_app_bootstrap()`
- `complete_first_run_setup(category_ids)`
- `get_app_settings()`
- `update_app_settings(patch)`
- `set_autostart(enabled)`
- `set_theme_mode("system")`

### 分类与品种

- `list_categories()`
- `set_category_enabled(category_id, enabled)`
- `list_instruments(category_id?)`
- `set_instrument_collection_enabled(instrument_id, enabled)`
- `search_instruments(query)`
- `soft_delete_instrument(instrument_id)`

### 自选与行情

- `get_watchlist()`
- `update_watchlist_items(ordered_instrument_ids)`
- `add_watchlist_item(instrument_id)`
- `remove_watchlist_item(instrument_id)`
- `get_latest_quotes(instrument_ids?)`
- `get_price_bars(instrument_id, timeframe, from_ms, to_ms)`
- `get_quote_source_detail(instrument_id)`
- `get_fx_spread(range)`

### 预警

- `list_alert_rules(instrument_id?)`
- `create_alert_rule(payload)`
- `update_alert_rule(rule_id, payload)`
- `delete_alert_rule(rule_id)`
- `list_alert_events(filter)`

### 窗口与快捷键

- `set_window_mode(mode)`
- `toggle_window_pin()`
- `set_background_opacity(value)`
- `set_click_through(enabled)`
- `update_global_hotkeys(show_hide, click_through)`
- `get_window_state()`

### 备份与导出

- `create_backup(destination?)`
- `list_backups()`
- `verify_backup(backup_id)`
- `export_quotes(export_filter, format)`
- `set_backup_settings(schedule, retention_count, destination)`

## 8.3 建议 Events

- `quotes:updated`：报价有新值时推送。
- `collector:status`：分类/品种采集状态变化。
- `source:health`：来源健康状态变化。
- `alerts:triggered`：预警触发。
- `settings:changed`：设置变化。
- `app:shutdown`：应用退出前协调组件停止任务。

Event 必须带 event_id、occurred_at、schema_version，避免 UI 收到旧数据后覆盖新数据。

# 9. 采集调度器与异常处理

## 9.1 采集资格

一个品种只有满足以下全部条件才可采集：

`category.enabled == true AND instrument.collection_enabled == true AND instrument.not_deleted == true AND source.active == true`

## 9.2 调度器规则

- 以 source_id 为单位做全局限流；以 instrument/source binding 控制单品种轮询。
- 优先批量请求同一来源支持的多个品种，减少请求次数。
- 不能批量时按最小间隔排队执行。
- 对超时、429、5xx、解析错误分别处理；不要把业务错误当作瞬时网络错误无限重试。
- 指数退避建议带随机抖动；达到阈值后进入冷却/熔断，定期探活恢复。
- 应用退出时取消所有任务，等待安全收尾，设置最长退出等待时间（具体值由实现 Agent 提案）。
- 应用启动时恢复已启用的分类和品种，避免为同一 binding 启动重复 worker。

## 9.3 网络与市场时段

- 网络断开：保留最后有效报价；状态为 ERROR/STALE，不清空数据。
- 网络恢复：对 active binding 执行健康检查，随后恢复正常调度。
- 市场休市：显示 MARKET_CLOSED；不应为了达到 5 秒请求频率而高频请求。
- 来源未发布新报价：不重复写入相同数据；更新时间仍可显示最后获取时间。

# 10. 备份与导出

## 10.1 自动备份

- `[CONFIRMED]` 每日自动备份。
- `[CONFIRMED]` 默认保留最近 7 份备份。
- `[CONFIRMED]` 支持手动立即备份。
- `[CONFIRMED]` 备份目录可由用户指定。
- `[CONFIRMED]` 支持 Excel `.xlsx` 和 CSV `.csv` 导出。

## 10.2 备份一致性

- 不得在 WAL 模式下简单复制正在使用的主数据库文件并宣称备份成功。
- 使用 SQLite Backup API 或等价的安全快照方式。
- 备份完成后运行完整性校验（如 `PRAGMA integrity_check`）。
- 保存 manifest：应用版本、schema_version、生成时间、文件大小、校验信息。
- 备份失败必须显示通知/错误记录；不得静默失败。
- 自动清理仅删除超过保留数量的旧备份；不能删除唯一可用备份。
- 恢复流程必须先备份当前数据库，再验证目标备份，最后执行恢复。

## 10.3 导出字段

至少导出：品种名称/代码、分类、报价数值、币种、单位、报价类型、地区、品级、来源名称、市场报价时间、应用获取时间、数据状态。

支持按单品种、多品种、时间范围过滤。Excel 建议每个品种单独工作表或按类别分表；CSV 可按品种/查询导出。若导出包含不同币种/单位，必须保留单位列，不得合并为一个没有口径的价格列。

# 11. 窗口、系统能力与权限

## 11.1 Tauri 插件建议

使用官方 Tauri 2 插件或经审核的系统 API：

- Global Shortcut：全局快捷键。
- Notification：Windows 系统通知。
- Autostart：开机启动开关。
- Single Instance：单实例限制。

插件权限必须在 Tauri capabilities 中按最小权限原则配置；不得为了方便开放所有命令。

## 11.2 透明与毛玻璃

- D 模式使用 `transparent: true`，WebView 根背景透明。
- 使用 Windows 原生 Acrylic/Window Effects；前端背景层保留可调 alpha，文字和图表不透明。
- Windows 10/11 分别验证效果；不支持时按第 2.4 节兼容降级。
- 背景层不透明度 40%–100%，建议默认 85%。
- 不得对最外层根容器使用整体 opacity。

## 11.3 鼠标穿透

- 通过 Tauri 窗口忽略鼠标事件能力实现；Tauri Window API 提供 `setIgnoreCursorEvents`。
- 穿透状态通过 Ctrl+Shift+P 热键关闭；不能依赖鼠标点击恢复。
- 重启后默认关闭穿透。
- 鼠标穿透与置顶、透明、窗口模式各自独立。

## 11.4 窗口记忆

保存：上次模式、坐标、宽高、显示器标识（若可获得）、置顶状态、D 模式背景不透明度。恢复坐标前校验窗口是否仍落在当前可见显示区域；无效时移动到主屏幕安全区域。

# 12. 推荐项目目录结构

```text
bt-market-monitor/
├─ README.md
├─ CONTRIBUTING.md
├─ package.json
├─ pnpm-lock.yaml
├─ tsconfig.json
├─ vite.config.ts
├─ index.html
├─ src/
│  ├─ app/
│  │  ├─ App.tsx
│  │  ├─ router.tsx
│  │  └─ providers/
│  ├─ components/
│  │  ├─ window-shell/
│  │  ├─ quote-badge/
│  │  ├─ price-chart/
│  │  └─ status-indicator/
│  ├─ features/
│  │  ├─ onboarding/
│  │  ├─ compact-mode/
│  │  ├─ glass-mode/
│  │  ├─ detail-mode/
│  │  ├─ watchlist/
│  │  ├─ categories/
│  │  ├─ instruments/
│  │  ├─ alerts/
│  │  ├─ history/
│  │  ├─ backup-export/
│  │  └─ settings/
│  ├─ hooks/
│  ├─ services/tauri/
│  ├─ stores/
│  ├─ styles/
│  ├─ types/
│  └─ utils/
├─ src-tauri/
│  ├─ Cargo.toml
│  ├─ Cargo.lock
│  ├─ tauri.conf.json
│  ├─ capabilities/
│  ├─ icons/
│  ├─ migrations/
│  │  └─ 0001_initial_schema.sql
│  └─ src/
│     ├─ main.rs
│     ├─ lib.rs
│     ├─ commands/
│     ├─ domain/
│     ├─ adapters/
│     │  ├─ mod.rs
│     │  ├─ precious_metals/
│     │  ├─ china_gold/
│     │  ├─ industrial_metals/
│     │  ├─ energy/
│     │  ├─ fx/
│     │  └─ plastic_resins/
│     ├─ scheduler/
│     ├─ services/
│     │  ├─ quote_normalizer.rs
│     │  ├─ bar_aggregator.rs
│     │  ├─ alert_engine.rs
│     │  ├─ backup_service.rs
│     │  └─ export_service.rs
│     ├─ repositories/
│     ├─ database/
│     ├─ system/
│     ├─ errors/
│     └─ telemetry/
├─ docs/
│  ├─ ARCHITECTURE.md
│  ├─ DATA_SOURCES.md
│  ├─ API_CONTRACTS.md
│  ├─ TEST_PLAN.md
│  └─ ADR/
└─ tests/
   ├─ fixtures/
   ├─ integration/
   └─ e2e/
```

# 13. Agent 分工与开发顺序

## Agent 0：架构/集成负责人

职责：维护本文件、ADR、接口契约、分支集成、版本锁定、交付验收。

交付：架构图、API 合约、依赖锁文件、集成构建脚本、发布 checklist。

## Agent 1：前端/UI

职责：A/D/B 三态、系统主题跟随、自选列表、分类页面、设置页、详情图表、行情状态标签。

交付：React 页面与组件、响应状态、窗口布局、交互测试；不得直接请求外部行情源或访问 SQLite。

## Agent 2：Rust 行情内核

职责：统一数据模型、Adapter trait、动态调度、限流、重试、健康状态、规范化和 Event 推送。

交付：可测试的 scheduler、adapter framework、normalizer、status machine。

## Agent 3：数据源研究与 Adapter

职责：逐品种寻找免费来源，验证条款、稳定性、报价口径、市场时间、刷新频率和限频。

交付：`DATA_SOURCES.md` 来源清单、每个来源的证据记录、Adapter、固定测试 fixtures、未覆盖品种清单。

**硬性要求：** 不得仅凭搜索结果写“支持实时”；必须用实测并记录验证时间和数据状态。

## Agent 4：数据库/历史/备份

职责：Migration、Repository、行情写入、去重、K 线聚合、独立保留期限、SQLite 备份、XLSX/CSV 导出。

交付：可重复运行 migration、repository tests、备份恢复测试、导出样例。

## Agent 5：系统集成/预警

职责：全局快捷键、鼠标穿透、置顶、系统主题、Acrylic、系统通知、开机启动、单实例、退出清理。

交付：Windows 系统集成模块和 Windows 10/11 实机测试记录。

## Agent 6：QA

职责：单元、集成、端到端、数据准确性、故障恢复、长时间运行、Windows 兼容性。

交付：测试报告、缺陷列表、验收矩阵、发布阻断项。

## 推荐实施阶段

1. **阶段 0：技术验证** — 先验证 Windows Acrylic、窗口透明、点击穿透、全局快捷键、Toast、安装后开机启动；同时开展免费数据源调查。
2. **阶段 1：桌面骨架** — Tauri/React、三态窗口、主题、单实例、窗口状态、快捷键。
3. **阶段 2：数据内核** — SQLite、Registry、Adapter、scheduler、统一 Quote 模型、状态标签。
4. **阶段 3：首批行情** — 先打通数据源验证通过的品种；未通过品种标记不可用，不阻塞整体框架。
5. **阶段 4：图表与预警** — K 线聚合、涨跌计算、Alert State Machine、Windows 通知。
6. **阶段 5：历史和导出** — 保留期限、每日备份、恢复、XLSX/CSV。
7. **阶段 6：集成验收** — Windows 10/11、安装包、断网、长期运行、系统主题/缩放/多显示器。

# 14. 验收标准（Definition of Done）

## 14.1 桌面与窗口

- [ ] Win10 x64 和 Win11 x64 正常安装、启动和卸载。
- [ ] A/D/B 三种形态能通过点击切换。
- [ ] 三态切换不导致行情采集任务重启。
- [ ] 窗口能拖动、调整尺寸并记忆上次位置和尺寸。
- [ ] 手动置顶开关有效。
- [ ] Ctrl+Shift+G 默认显示/隐藏，且可自定义。
- [ ] Ctrl+Shift+P 默认穿透切换，且可自定义。
- [ ] 穿透开启后，快捷键仍能关闭穿透；重启后穿透默认关闭。
- [ ] D 模式毛玻璃可用；降级条件和表现明确。
- [ ] 背景透明度变化不影响文字与图表清晰度。
- [ ] 主题跟随 Windows 浅色/深色切换。
- [ ] 100%、125%、150%、200% 缩放和多显示器布局经过验证。

## 14.2 行情数据

- [ ] 首次启动分类选择生效，未选择分类不发起采集。
- [ ] 分类启用后默认启用已配置品种；单品种暂停/恢复有效。
- [ ] 关闭分类停止该分类请求但保留历史和规则。
- [ ] 收藏/取消收藏不改变后台采集状态。
- [ ] 每条报价能追溯来源、市场时间、获取时间、单位和报价口径。
- [ ] 实时、延迟、未知、陈旧、错误、休市状态准确展示。
- [ ] 5–10 秒目标在来源允许的品种上实现；受限来源遵守来源最小间隔。
- [ ] 相同报价不重复写入；不同来源/品级/地区不错误合并。
- [ ] 数据源失败不会拖垮其他分类。
- [ ] 来源切换能在 UI 上被识别。

## 14.3 图表与计算

- [ ] A 模式提供简化周期。
- [ ] B 模式提供完整周期。
- [ ] K 线区分来源原生数据和本地采集聚合数据。
- [ ] 不制造历史报价，不用填充数据掩盖缺口。
- [ ] 涨跌额/涨跌幅按上一交易日收盘参考计算；结算价明确标识。
- [ ] USD/CNH - USD/CNY 价差只有在时间同步校验通过后才显示为同步价差。

## 14.4 预警

- [ ] 指定价格、涨跌金额、涨跌幅规则可创建、修改、删除、启停。
- [ ] 涨跌幅基准采用上一交易日收盘价/经标注的结算价参考。
- [ ] 条件首次成立时只通知一次。
- [ ] 条件恢复正常后重新布防，再次满足时可通知。
- [ ] 陈旧/错误数据不触发新预警。
- [ ] Windows 安装版系统通知验证通过。

## 14.5 本地数据/备份

- [ ] SQLite 数据可跨应用重启保存。
- [ ] 每个品种有独立保存期限。
- [ ] 自动每日备份、保留最近 7 份、手动备份和自定义路径有效。
- [ ] 备份校验和恢复流程验证通过。
- [ ] XLSX 和 CSV 可以按品种/时间范围导出。
- [ ] 导出保留币种、单位、来源、报价时间及报价类型。

## 14.6 退出与启动

- [ ] 关闭按钮真正退出应用并停止任务。
- [ ] 程序退出前完成待提交数据库写入。
- [ ] 程序重新启动恢复分类、品种、自选和窗口设置。
- [ ] 开机启动设置开关有效；默认值按第 18 节确认。
- [ ] 单实例限制有效；重复启动会聚焦已有实例，而非创建第二套采集任务。

# 15. 日志、诊断与错误码

建议使用结构化日志（tracing），按大小/日期轮转，日志中不保存 API 密钥或敏感信息。日志目录位于应用本地数据目录。

错误类别建议：

- `SOURCE_RATE_LIMITED`
- `SOURCE_UNAVAILABLE`
- `SOURCE_PARSE_FAILED`
- `SOURCE_TERMS_UNVERIFIED`
- `QUOTE_STALE`
- `QUOTE_TIMESTAMP_INVALID`
- `QUOTE_UNIT_MISMATCH`
- `MARKET_CLOSED`
- `DB_BUSY`
- `DB_MIGRATION_FAILED`
- `BACKUP_FAILED`
- `BACKUP_INTEGRITY_FAILED`
- `EXPORT_FAILED`
- `HOTKEY_CONFLICT`
- `WINDOW_EFFECT_UNAVAILABLE`
- `NOTIFICATION_UNAVAILABLE`

诊断页面至少显示：分类状态、品种状态、数据源状态、最后获取时间、错误摘要、数据库位置、最近备份时间和当前应用版本。

# 16. 性能和可靠性要求

产品方尚未指定 CPU、内存、安装包体积、最大品种数量等硬指标，因此 Agent 不得自作主张把未经确认的数字写成正式 SLA。

Agent 应在原型阶段测量并提交以下数据，随后向产品方确认目标：

- 空闲时 CPU / 内存占用；
- 30 个以上监控序列时的 CPU / 内存占用；
- 24 小时连续运行稳定性；
- SQLite 数据增长速率；
- A/D/B 切换耗时；
- 冷启动耗时；
- 安装包体积；
- 数据源失败时的重试和恢复时间。

# 17. 安全、许可和风险控制

1. 所有网络请求仅访问经登记的数据源；禁止隐藏来源或伪装绕过限制。
2. API Key（若未来经批准引入免费 Key）不得写入前端代码或日志；优先使用系统安全存储。V1.0 默认不需要付费 Key。
3. Tauri capabilities 按最小权限原则设置；不要开放任意 shell、文件系统和 URL 权限。
4. 导入备份文件时校验结构、版本和完整性；不要直接执行备份中任何脚本或内容。
5. CSV 导出应防范公式注入：以 `=`, `+`, `-`, `@` 开头的用户可控文本字段需要安全转义。
6. 数据源免费不等于允许无限量自动请求或允许再分发。必须核对源站条款、许可、归属要求及个人使用范围。
7. 若某来源突然不可用，不应立即高频切换多个站点并触发连锁封禁；按退避和限频策略执行。
8. V1.0 只做行情参考，不做交易决策；详情页应显示数据状态和来源。

# 18. 待开发 Agent 调研并向产品方确认的清单

**产品方要求：其余未决问题交由开发团队在实施过程中整理、按模块向产品方提问。本节是正式问题池，不得由 Agent 擅自假设为已确认。**

## 18.1 数据源与报价口径（最高优先级）

- [OPEN-DS-01] XAU/USD 与 XAG/USD：可用免费来源、报价延迟、数据许可、限频和是否支持历史数据。
- [OPEN-DS-02] Au99.99 与 Au(T+D)：免费来源、交易时间、单位、收盘/结算参考口径、是否可程序化访问。
- [OPEN-DS-03] 铜/铝/锌上海/华东现货及全国均价：地区定义、牌号、均价统计口径、报价发布频率、是否允许历史保存。
- [OPEN-DS-04] WTI/Brent 近月连续：采用交易所/公开来源的连续合约还是应用自建；换月规则、拼接方式、结算价/收盘价语义。
- [OPEN-DS-05] USD/CNY 与 USD/CNH：免费来源、在岸/离岸报价类型、报价时间、同步时间窗口、是否支持历史回补。
- [OPEN-DS-06] PVC/PP/PE/ABS/PS/PET/PC：每个品种的牌号/地区/报价类型、是否有免费可程序化来源。不得把不同牌号报价合并。
- [OPEN-DS-07] 若免费来源需要注册免费 API Key，产品方是否接受；若产品方不接受，则只使用无 Key 来源。
- [OPEN-DS-08] 是否允许来源只提供日度/延迟数据的品种显示在首版，还是首版仅展示达到某个更新频率的品种。

## 18.2 行情和计算规则

- [OPEN-MKT-01] 各市场时区、交易日历、假日表的来源和更新方式。
- [OPEN-MKT-02] “上一交易日收盘价”来源缺失时是否接受结算价替代；需逐品种确认。
- [OPEN-MKT-03] FX 在岸/离岸价差允许的最大时间差（例如 30 秒/60 秒/其他）；不可直接假定。
- [OPEN-MKT-04] 5–10 秒目标轮询的具体默认值及每类数据源的覆盖优先级。
- [OPEN-MKT-05] 对来源无变化但请求成功的行情，UI 如何区分“采集正常”和“价格未更新”。
- [OPEN-MKT-06] 期货连续合约换月方法和换月日是否显示图表标记。

## 18.3 历史、保留和备份

- [OPEN-HIS-01] 每个品种默认保存期限：7 天、30 天、90 天、180 天、1 年、3 年或永久；产品方已确认“每品种独立”，但未指定默认值。
- [OPEN-HIS-02] 是否提供自定义保存天数。
- [OPEN-HIS-03] 原始行情、分钟 K 线、小时 K 线、日线是否分别设置保存期限。
- [OPEN-HIS-04] 自动备份路径默认值；若路径不可用是否回退到本地 AppData。
- [OPEN-HIS-05] 备份压缩、加密是否需要；目前未确认加密密码功能。

## 18.4 窗口与交互

- [OPEN-UI-01] A/D/B 三种模式的初始宽高、最小尺寸、默认位置和显示行数。
- [OPEN-UI-02] D 模式背景不透明度默认 85% 已作为建议，但产品方是否确认该默认值；范围 40%–100% 已确认。
- [OPEN-UI-03] 置顶默认开/关。
- [OPEN-UI-04] 开机启动默认开/关；只确认提供设置开关。
- [OPEN-UI-05] A 模式是否轮播自选品种、最大显示行数、滚动行为。
- [OPEN-UI-06] 系统浅色/深色下的涨跌颜色规则（国内金融习惯与国际金融习惯可能相反）。
- [OPEN-UI-07] D 模式不支持 Acrylic 时，是否接受自动降级为半透明背景；本文建议接受降级并明确提示。
- [OPEN-UI-08] 价差、预警和行情列表的展示优先级。

## 18.5 预警与快捷键

- [OPEN-ALT-01] 每个品种允许创建的预警规则数量上限。
- [OPEN-ALT-02] 预警条件恢复的边界逻辑已按“回到阈值正常侧”设计；是否需要额外迟滞区间。
- [OPEN-ALT-03] Windows 通知被关闭或勿扰时，是否需要在应用内提供未送达记录/状态提示（建议需要）。
- [OPEN-SYS-01] 默认快捷键 Ctrl+Shift+G、Ctrl+Shift+P 已确认；遇冲突时是否弹出快捷键编辑引导。

## 18.6 发布和维护

- [OPEN-REL-01] 是否需要代码签名证书；若没有证书，安装时 Windows SmartScreen 可能出现信任提示，需提前说明。
- [OPEN-REL-02] 安装目录选择：仅当前用户安装还是全机器安装。
- [OPEN-REL-03] 软件自动更新是否纳入 V1.0（当前未确认，建议暂不纳入）。
- [OPEN-REL-04] 数据库损坏时是否允许应用自动修复/从备份恢复；必须先备份损坏库，不可静默覆盖。
- [OPEN-REL-05] 是否需要日志导出包供 Agent 诊断。

# 19. 最终交付物清单

| 文件/目录 | 用途 | 负责 Agent | 验收标准 | 必须 |
|---|---|---|---|---|
| `README.md` | 安装、开发、运行说明 | Agent 0 | 新开发者按说明可构建项目 | 是 |
| `docs/ARCHITECTURE.md` | 系统架构与模块边界 | Agent 0 | 与代码一致、包含架构图 | 是 |
| `docs/DATA_SOURCES.md` | 免费来源、条款、频率、实测证据 | Agent 3 | 每个 ACTIVE 来源有证据；未验证来源标记清楚 | 是 |
| `docs/API_CONTRACTS.md` | Commands、Events、TypeScript/Rust DTO | Agent 0/2 | 前后端签名一致 | 是 |
| `src-tauri/migrations/0001_initial_schema.sql` | 初始数据库 Schema | Agent 4 | 可从空库创建；通过 SQLite 测试 | 是 |
| `src-tauri/src/adapters/` | 行情来源适配器 | Agent 2/3 | 有单测、限频、错误处理、状态标记 | 是 |
| `src/` | 三态窗口和管理 UI | Agent 1 | 通过 UI 验收矩阵 | 是 |
| `docs/TEST_PLAN.md` | 测试策略、用例、结果 | Agent 6 | 关键用例有实际结果 | 是 |
| `docs/OPEN_QUESTIONS.md` | 待产品确认问题及答复记录 | Agent 0 | 每项有负责人、优先级、状态、答案 | 是 |
| `release/` | Windows 安装包 | Agent 0/5 | Win10/11 安装、运行、卸载通过 | 是 |
| `CHANGELOG.md` | 版本变化 | Agent 0 | 记录新增、修改、修复 | 是 |

# 20. 建议的首版发布门槛

V1.0 不要求每个目标品种在第一天都接通，但要求：

1. 桌面框架、三态窗口、系统快捷键、主题、鼠标穿透、置顶和退出行为达到验收标准。
2. 至少有一批经来源验证的品种完整跑通“采集→标准化→显示→历史→图表→预警→导出”闭环。
3. 尚未找到合格免费来源的品种明确显示 `UNAVAILABLE` 或“待接入”，不得用模拟行情填充。
4. 所有已接入来源都在 `DATA_SOURCES.md` 里记录证据、限制、市场时间和免费属性。
5. SQLite 备份/恢复、单品种保留期限、XLSX/CSV 导出通过测试。
6. Windows 10 与 Windows 11 的正式安装包测试通过。
7. P0 缺陷清零；所有未关闭 P1/P2 缺陷有清晰影响、规避方法和负责人。

---

# 附录 A：官方技术参考

以下链接是技术实现时应优先查阅的官方资料。开发开始时，Agent 必须重新核对当前版本和 API，不要复制过时示例。

1. Tauri 2 Windows prerequisites：<https://v2.tauri.app/start/prerequisites/>
2. Tauri 2 Windows installer：<https://v2.tauri.app/distribute/windows-installer/>
3. Tauri 2 Window API：<https://v2.tauri.app/reference/javascript/api/namespacewindow/>
4. Tauri 2 Global Shortcut plugin：<https://v2.tauri.app/plugin/global-shortcut/>
5. Tauri 2 Notification plugin：<https://v2.tauri.app/plugin/notification/>
6. Tauri 2 Autostart plugin：<https://v2.tauri.app/plugin/autostart/>
7. Tauri 2 Single Instance plugin：<https://v2.tauri.app/plugin/single-instance/>
8. SQLite official documentation：<https://www.sqlite.org/docs.html>
9. Apache ECharts documentation：<https://echarts.apache.org/en/index.html>
10. Rust documentation：<https://doc.rust-lang.org/>

# 附录 B：变更记录

| 版本 | 日期 | 变化 |
|---|---|---|
| v0.1 | 2026-11-30 | 将产品讨论中已确认的目标品种、交互方式、技术栈、部署、采集、预警、历史、备份、主题和待确认问题整理为 Agent 交接基线。 |
