using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
namespace WatchingDot;
internal sealed class BigMessages{
 internal Task<JsonElement> ProxyTransportAsync(string p,Dictionary<string,string>? f,CancellationToken c)=>throw new Exception("network forbidden in fixture");
}
static class MeterFixture {
 static async Task Main(){
  var k="01234567-0123-4567-89ab-0123456789ab";var at=1760000000000L;int checks=0;
  void Check(bool b){if(!b)throw new Exception($"fixture assertion {checks+1}");checks++;}
  void Reject(Action a){try{a();throw new Exception("should reject argument");}catch(ArgumentException){checks++;}}
  object Row(long time,string kind,long? total,string? model=null)=>new{at=time,key=k,model,kind,totalTokens=total,inputTokens=total,cachedInputTokens=0,outputTokens=1,reasoningOutputTokens=(long?)null};
  object Window(double r,long reset)=>new{remaining=r,reset};
  var fixture=JsonSerializer.SerializeToElement(new{
   groups=new[]{new{requests=2,failed=0,inputTokens=50,outputTokens=5,kind="official"},new{requests=1,failed=1,inputTokens=0,outputTokens=0,kind="unknown"}},
   tips=true, accounts=new[]{new{at,snapshot=new{five=Window(80,1760000100),week=Window(65,1760000300)}}},
   timeline=new[]{Row(at,"official",40,"fixture"),Row(at,"official",10,"fixture"),Row(at+300000,"estimated",20,"fixture"),Row(at+600000,"unknown",null),Row(at+900000,"official",null,"fixture")},
   quotaHistory=new[]{new{account="synthetic",observations=2,sampled=false,points=new[]{new{at,snapshot=new{five=Window(80,1760000100),week=Window(65,1760000300)}},new{at=at+300000,snapshot=new{five=Window(100,1760018100),week=Window(64,1760000300)}}}}},
   observedModels=new[]{"fixture"},bucketMs=300000
  });
  int calls=0;
  var api=new NativeProxyApi((route,form,_)=>{
   Check(route=="api/codex-proxy/admin/statistics"&&form!=null);
   using var cfg=JsonDocument.Parse(form!["config"]);var c=cfg.RootElement;Check(c.GetProperty("interval").GetString()=="5m"&&c.GetProperty("keys")[0].GetString()==k&&c.GetProperty("models")[0].GetString()=="fixture");
   calls++;return Task.FromResult(fixture);
  });
  var query=new ProxyMeterQuery(at-3600000,at+3600000,new[]{k},new[]{"fixture"},"5m");
  var r=await api.Meter(query,default);
  Check(calls==1&&r.Totals.Requests==3&&r.Totals.UnknownRequests==1&&r.Totals.Input==50&&r.Totals.Tips);
  var lines=r.TokenLines(0,1,new Dictionary<string,string>{{k,"Synthetic Key"}});
  Check(lines.Length==2&&lines[0].Title.Contains("Synthetic Key")&&lines[0].Points[0].Value==50&&lines[0].Points[^1].Value==null);
  Check(lines[1].Estimated&&lines[1].Points.Single().Value==20);
  Check(r.Quota.Length==2&&r.Quota[0].Points.Length==3&&r.Quota[0].Points[1].Value==null&&r.Quota[1].Points.Length==2);
  Check(r.Accounts.Single().Five==80&&r.Accounts.Single().Week==65&&r.BucketMs==300000);
  Check(r.ObservedModels.SequenceEqual(new[]{"fixture"}));
  Reject(()=> (query with{From=at,To=at}).Json());
  Reject(()=> (query with{Keys=new[]{"invalid"}}).Json());
  Reject(()=> (query with{Interval="5m",From=at,To=at+30*86400000L}).Json());
  Check(r.TokenLines(4,0,new Dictionary<string,string>()).Length==0);
  Check(NativeProxyMeter.Parse(JsonSerializer.SerializeToElement(new{groups=Array.Empty<object>(),timeline=Array.Empty<object>()})).Tokens.Length==0);
  Console.WriteLine($"Native Proxy meter fixture: {checks} assertions passed; no network, synthetic data only.");
 }
}
