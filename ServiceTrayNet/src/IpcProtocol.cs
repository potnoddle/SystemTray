namespace ServiceTrayNet;

public static class IpcProtocol
{
    public const string PipeName = "ServiceManager";
    public const string FullPipePath = @"\\.\pipe\ServiceManager";

    public const string CmdList       = "list";
    public const string CmdGetService = "get_service";
    public const string CmdStart      = "start";
    public const string CmdStop       = "stop";
    public const string CmdRestart    = "restart";
    public const string CmdStartGroup = "start_group";
    public const string CmdStopGroup  = "stop_group";
    public const string CmdStatus     = "status";
    public const string CmdReload     = "reload";
}
