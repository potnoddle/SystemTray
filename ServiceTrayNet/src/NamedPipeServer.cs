using System;
using System.IO;
using System.IO.Pipes;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace ServiceTrayNet;

public sealed class NamedPipeServer : IDisposable
{
    private readonly Func<string, string> _handler;
    private readonly CancellationTokenSource _cts = new();
    private Task? _workerTask;
    private bool _disposed;

    public NamedPipeServer(Func<string, string> handler)
    {
        _handler = handler;
    }

    public void Start()
    {
        if (_workerTask != null) return;
        _workerTask = Task.Run(() => ServerLoopAsync(_cts.Token));
        Logger.Instance.Info($"Named Pipe IPC Server started on {IpcProtocol.FullPipePath}");
    }

    public void Stop()
    {
        if (_cts.IsCancellationRequested) return;
        _cts.Cancel();

        try
        {
            // Wake WaitForConnection if blocking
            using var wakeClient = new NamedPipeClientStream(".", IpcProtocol.PipeName, PipeDirection.InOut);
            wakeClient.Connect(150);
        }
        catch
        {
            // Ignore wake failures during shutdown
        }

        try
        {
            _workerTask?.Wait(1000);
        }
        catch
        {
            // Ignore shutdown wait exceptions
        }

        Logger.Instance.Info("Named Pipe IPC Server stopped.");
    }

    private async Task ServerLoopAsync(CancellationToken ct)
    {
        while (!ct.IsCancellationRequested)
        {
            NamedPipeServerStream? pipe = null;
            try
            {
                pipe = new NamedPipeServerStream(
                    IpcProtocol.PipeName,
                    PipeDirection.InOut,
                    NamedPipeServerStream.MaxAllowedServerInstances,
                    PipeTransmissionMode.Message,
                    PipeOptions.Asynchronous | PipeOptions.CurrentUserOnly,
                    65536,
                    65536);

                await pipe.WaitForConnectionAsync(ct).ConfigureAwait(false);
                if (ct.IsCancellationRequested)
                {
                    break;
                }

                string request = ReadMessage(pipe);
                if (!string.IsNullOrEmpty(request))
                {
                    Logger.Instance.Debug($"IPC Pipe Request: {request}");
                    string response = _handler(request);
                    Logger.Instance.Debug($"IPC Pipe Response: {response}");

                    byte[] respBytes = Encoding.UTF8.GetBytes(response);
                    await pipe.WriteAsync(respBytes, 0, respBytes.Length, ct).ConfigureAwait(false);
                    await pipe.FlushAsync(ct).ConfigureAwait(false);
                    pipe.WaitForPipeDrain();
                }

                pipe.Disconnect();
            }
            catch (OperationCanceledException)
            {
                break;
            }
            catch (Exception ex)
            {
                Logger.Instance.Error($"NamedPipeServer error: {ex.Message}");
                await Task.Delay(250, ct).ConfigureAwait(false);
            }
            finally
            {
                pipe?.Dispose();
            }
        }
    }

    private static string ReadMessage(NamedPipeServerStream pipe)
    {
        using var ms = new MemoryStream();
        var buffer = new byte[4096];
        do
        {
            int bytesRead = pipe.Read(buffer, 0, buffer.Length);
            if (bytesRead <= 0) break;
            ms.Write(buffer, 0, bytesRead);
        } while (!pipe.IsMessageComplete);

        return Encoding.UTF8.GetString(ms.ToArray());
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        Stop();
        _cts.Dispose();
    }
}
