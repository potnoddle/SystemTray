using System;
using System.IO;
using System.IO.Pipes;
using System.Text;
using System.Text.Json;

namespace ServiceTrayNet;

public static class NamedPipeClient
{
    public static bool SendRequest(string requestJson, out string outResponse, int timeoutMs = 5000)
    {
        try
        {
            using var client = new NamedPipeClientStream(".", IpcProtocol.PipeName, PipeDirection.InOut, PipeOptions.CurrentUserOnly);
            client.Connect(timeoutMs);
            client.ReadMode = PipeTransmissionMode.Message;

            byte[] reqBytes = Encoding.UTF8.GetBytes(requestJson);
            client.Write(reqBytes, 0, reqBytes.Length);
            client.Flush();

            using var ms = new MemoryStream();
            var buffer = new byte[4096];
            do
            {
                int read = client.Read(buffer, 0, buffer.Length);
                if (read <= 0) break;
                ms.Write(buffer, 0, read);
            } while (!client.IsMessageComplete);

            if (ms.Length == 0)
            {
                outResponse = "{\"status\":\"error\",\"error\":\"Empty response from named pipe\"}";
                return false;
            }

            outResponse = Encoding.UTF8.GetString(ms.ToArray());
            return true;
        }
        catch (TimeoutException)
        {
            outResponse = "{\"status\":\"error\",\"error\":\"ServiceManager tray application is not running or pipe is busy.\"}";
            return false;
        }
        catch (Exception ex)
        {
            var escaped = JsonSerializer.Serialize(ex.Message);
            outResponse = $"{{\"status\":\"error\",\"error\":{escaped}}}";
            return false;
        }
    }
}
