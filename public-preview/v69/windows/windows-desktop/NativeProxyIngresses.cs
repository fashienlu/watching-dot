using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace WatchingDot;
internal sealed record NativePublicIngress(long VerifiedAtUnixMs);
internal sealed record NativeProxyIngress(string Label,string Base,bool Ollama,string Hint)
{
    internal string OpenAiBase=>Base+"/v1";
    internal string Protocols=>Ollama?"Responses / Chat Completions（兼容转换） / Ollama（兼容转换）":"Responses / Chat Completions（兼容转换）";
    internal string RouteLabel(string url)=>url.EndsWith("/v1/responses")?"Responses":url.EndsWith("/v1/chat/completions")?"Chat Completions（兼容转换）":url.EndsWith("/api/chat")?"Ollama Chat（兼容转换）":url.EndsWith("/api/generate")?"Ollama Generate（兼容转换）":url.EndsWith("/v1/models")?"模型列表":url.EndsWith("/v1/key-info")?"Key 信息":url.EndsWith("/v1/quota")?"额度":url.EndsWith("/v1/pricing")?"计价":url.EndsWith("/api/tags")?"Ollama 模型目录":"Ollama 模型详情";
    internal IEnumerable<(string Method,string Url)> Routes(){
        yield return ("POST",Base+"/v1/responses");
        yield return ("GET",Base+"/v1/models");
        yield return ("POST",Base+"/v1/chat/completions");
        if(Ollama){
            yield return ("POST",Base+"/api/chat");yield return ("POST",Base+"/api/generate");
            yield return ("GET",Base+"/api/tags");yield return ("POST",Base+"/api/show");
        }
    }
}
internal static class NativeProxyIngresses{
    // No owner-verified public endpoint is configured in the preview.
    internal static NativePublicIngress? Parse(JsonElement root,long now)=>null;
    internal static NativeProxyIngress[] List(NativePublicIngress? receipt)=>new[]{new NativeProxyIngress("Local host","http://127.0.0.1:18451",true,"Only for the local computer when a proxy is actually configured.")};
    internal static string[] Models(IEnumerable<string> advertised)=>advertised.Where(x=>x!=null&&Regex.IsMatch(x,@"\A[A-Za-z0-9][A-Za-z0-9_.:/-]{0,127}\z")).Distinct(StringComparer.Ordinal).Take(256).ToArray();
}
