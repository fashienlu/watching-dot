package wd.monitor;

import java.util.Set;
import java.util.HashSet;

final class PrivateHosts {
    static Set<String> parse(String configured) {
        HashSet<String> out=new HashSet<>();
        if(configured!=null)for(String part:configured.split(",")){
            String host=part.trim(); if(isPrivate(host))out.add(host);
        }
        return Set.copyOf(out);
    }
    static boolean isPrivate(String host) {
        if(host==null||!host.matches("(0|[1-9][0-9]{0,2})(\\.(0|[1-9][0-9]{0,2})){3}"))return false;
        String[] parts=host.split("\\.");int[] n=new int[4];
        for(int i=0;i<4;i++){n[i]=Integer.parseInt(parts[i]);if(n[i]>255)return false;}
        return n[0]==10|| (n[0]==172&&n[1]>=16&&n[1]<=31)|| (n[0]==192&&n[1]==168)|| (n[0]==100&&n[1]>=64&&n[1]<=127);
    }
}
