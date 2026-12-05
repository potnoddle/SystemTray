using System.Collections.Generic;
using YamlDotNet.Serialization;

namespace ServiceTrayNet;

public sealed class Config
{
    [YamlMember(Alias = "services")]
    public List<ServiceItem> Services { get; set; } = new();

    [YamlMember(Alias = "groups")]
    public Dictionary<string, GroupInfo> Groups { get; set; } = new();
}

public sealed class ServiceItem
{
    [YamlMember(Alias = "name")]
    public string Name { get; set; } = string.Empty;

    [YamlMember(Alias = "start")]
    public string Start { get; set; } = string.Empty;

    [YamlMember(Alias = "stop")]
    public string Stop { get; set; } = string.Empty;

    [YamlMember(Alias = "open")]
    public string Open { get; set; } = string.Empty;

    [YamlMember(Alias = "auto_open")]
    public bool AutoOpen { get; set; }

    [YamlMember(Alias = "requires_docker")]
    public bool RequiresDocker { get; set; }

    [YamlMember(Alias = "group")]
    public string Group { get; set; } = string.Empty;

    [YamlMember(Alias = "check_port")]
    public int CheckPort { get; set; }

    [YamlMember(Alias = "check_process")]
    public string CheckProcess { get; set; } = string.Empty;

    [YamlMember(Alias = "depends_on")]
    public List<string> DependsOn { get; set; } = new();
}

public sealed class GroupInfo
{
    [YamlMember(Alias = "description")]
    public string Description { get; set; } = string.Empty;
}

public enum ServiceState
{
    Stopped,
    Starting,
    Running,
    Stopping
}

public enum TrayStatus
{
    Stopped,
    Starting,
    Stopping,
    Running
}

public sealed class RuntimeServiceState
{
    public ServiceState State { get; set; } = ServiceState.Stopped;
    public long TransitionStartTick { get; set; }
    public bool PendingAutoOpen { get; set; }
    public bool PendingStart { get; set; }
    public bool PendingRestart { get; set; }
}
